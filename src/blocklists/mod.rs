//! Blocklists from anywhere, merged into one that Conduit hosts and hands to every fetcher.
//!
//! Each list is downloaded, read and kept as a plain file in `<data_dir>/blocklists`, so nothing
//! stays in memory: big lists have hundreds of thousands of lines, and they're needed only when a
//! list changes or someone searches. A download that fails keeps the copy from before.

pub mod ranges;

use crate::config::{BlocklistsConfig, ConfigManager, RetrieverClientType};
use crate::db::{notices::NewNotice, Database};
use crate::engines::registry::TaskHandle;
use crate::fetcher::FetcherPool;
use chrono::{DateTime, Duration, Utc};
use fetcher_core::HostedBlocklist;
use futures_util::StreamExt;
use ranges::{Entry, Line};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::collections::BTreeMap;
use std::io::{BufRead, BufReader, BufWriter, Read, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use tracing::{info, warn};
use utoipa::ToSchema;

/// The entries typed into Conduit itself, kept like any other list.
pub const OWN: &str = "own";
const ALLOWED: &str = "allowed";
const MAX_DOWNLOAD: usize = 100 * 1024 * 1024;
const MAX_UNPACKED: u64 = 256 * 1024 * 1024;
const MAX_ENTRIES_PER_SOURCE: usize = 2_000_000;
/// Fetchers block addresses, not names, so names are looked up. Lists made for ad blockers have
/// hundreds of thousands, which would take hours and bury the DNS server.
const MAX_HOSTS: usize = 2000;
const RETRY_MINUTES: i64 = 30;
/// Tries in a row before the bell mentions it.
const TELL_AFTER: u32 = 3;
pub const SEARCH_LIMIT: usize = 200;

static WAKE: tokio::sync::Notify = tokio::sync::Notify::const_new();
static FORCE: AtomicBool = AtomicBool::new(false);
static BUSY: AtomicBool = AtomicBool::new(false);

/// Looks at the settings again now; `refresh` also downloads every list again.
pub fn wake(refresh: bool) {
    if refresh {
        FORCE.store(true, Ordering::SeqCst);
    }
    WAKE.notify_one();
}

pub fn busy() -> bool {
    BUSY.load(Ordering::SeqCst) || FORCE.load(Ordering::SeqCst)
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, ToSchema)]
#[serde(default)]
pub struct SourceState {
    #[serde(skip_serializing_if = "String::is_empty")]
    digest: String,
    /// When the copy in use was downloaded.
    pub fetched_at: Option<DateTime<Utc>>,
    pub tried_at: Option<DateTime<Utc>>,
    pub entries: usize,
    /// Host names in the list, and how many of those had no address.
    pub hosts: usize,
    pub hosts_without_address: usize,
    /// Names past the limit, which weren't looked up.
    pub hosts_skipped: usize,
    pub unreadable: usize,
    pub error: Option<String>,
    pub failures: u32,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, ToSchema)]
#[serde(default)]
pub struct NodeState {
    #[serde(skip_serializing_if = "String::is_empty")]
    revision: String,
    pub applied_at: Option<DateTime<Utc>>,
    pub tried_at: Option<DateTime<Utc>>,
    /// How many ranges the fetcher says it uses.
    pub rules: i64,
    pub error: Option<String>,
    /// The fetcher can't take a list at all; it's asked again once a day.
    pub unsupported: bool,
    pub failures: u32,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct State {
    pub sources: BTreeMap<String, SourceState>,
    pub nodes: BTreeMap<String, NodeState>,
    inputs: String,
    revision: String,
    pub updated_at: Option<DateTime<Utc>>,
    pub ranges: usize,
    pub v4_percent: f64,
}

fn hex(hash: &[u8]) -> String {
    hash[..12].iter().map(|b| format!("{b:02x}")).collect()
}

fn digest(s: &str) -> String {
    hex(&Sha256::digest(s.as_bytes()))
}

/// Part of the hosted list's address. Fetchers can't send a password when they download it.
pub fn key(jwt_secret: &str) -> String {
    digest(&format!("conduit hosted blocklist {jwt_secret}"))
}

pub fn dir(data_dir: &str) -> PathBuf {
    Path::new(data_dir).join("blocklists")
}

pub fn combined(dir: &Path, v4_only: bool) -> PathBuf {
    dir.join(if v4_only { "combined-ipv4.p2p" } else { "combined.p2p" })
}

fn source_file(dir: &Path, id: &str) -> PathBuf {
    dir.join(format!("list-{}.tsv", digest(id)))
}

pub fn load_state(dir: &Path) -> State {
    std::fs::read(dir.join("state.json")).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default()
}

fn save_state(dir: &Path, state: &State) -> anyhow::Result<()> {
    let tmp = dir.join("state.part");
    std::fs::write(&tmp, serde_json::to_vec_pretty(state)?)?;
    Ok(std::fs::rename(tmp, dir.join("state.json"))?)
}

pub async fn run_loop(config_mgr: ConfigManager, pool: Arc<FetcherPool>, db: Database, handle: TaskHandle) {
    loop {
        handle.beat();
        let config = config_mgr.get().await;
        let (cfg, dir, key) = (config.blocklists.clone(), dir(&config.system.data_dir), key(&config.system.jwt_secret));
        drop(config);
        let force = FORCE.load(Ordering::SeqCst);
        match run_once(&cfg, &dir, &key, &pool, &db, force).await {
            Ok(()) => handle.tick(),
            Err(e) => {
                warn!("Blocklists: {e}");
                handle.tick_err(e.to_string());
            }
        }
        if force {
            FORCE.store(false, Ordering::SeqCst);
        }
        BUSY.store(false, Ordering::SeqCst);
        tokio::select! {
            _ = WAKE.notified() => {}
            _ = tokio::time::sleep(std::time::Duration::from_secs(60)) => {}
        }
    }
}

fn older(t: Option<DateTime<Utc>>, by: Duration) -> bool {
    t.is_none_or(|t| Utc::now() - t >= by)
}

async fn run_once(cfg: &BlocklistsConfig, dir: &Path, key: &str, pool: &Arc<FetcherPool>, db: &Database, force: bool) -> anyhow::Result<()> {
    let mut state = load_state(dir);
    if !cfg.enabled && state.nodes.is_empty() {
        db.notices_sync("blocklist:", &[])?;
        return Ok(());
    }
    std::fs::create_dir_all(dir)?;
    if cfg.enabled {
        update_sources(cfg, dir, &mut state, force).await?;
        combine_if_changed(cfg, dir, &mut state).await?;
    }
    push(cfg, dir, key, pool, &mut state, force).await?;

    let mut open = Vec::new();
    let mut tell = |key: String, title: String, message: String| {
        open.push(NewNotice { key: format!("blocklist:{key}"), kind: "blocklist".into(), title, message, target: None, app: None, zone_id: None });
    };
    if cfg.enabled {
        for s in cfg.sources.iter().filter(|s| s.enabled) {
            if let Some(st) = state.sources.get(&s.id).filter(|st| st.failures >= TELL_AFTER) {
                let kept = if st.fetched_at.is_some() { "The copy from before is still used." } else { "Nothing from it is blocked yet." };
                tell(format!("list:{}", s.id), format!("The blocklist \"{}\" can't be updated", s.name), format!("{} {kept}", st.error.as_deref().unwrap_or("The download failed.")));
            }
        }
    }
    for (name, n) in state.nodes.iter().filter(|(_, n)| n.failures >= TELL_AFTER && !n.unsupported) {
        tell(format!("node:{name}"), format!("{name} didn't take the blocklist"), n.error.clone().unwrap_or_default());
    }
    db.notices_sync("blocklist:", &open)?;
    Ok(())
}

async fn update_sources(cfg: &BlocklistsConfig, dir: &Path, state: &mut State, force: bool) -> anyhow::Result<()> {
    // Your own entries go through the same steps, from text instead of an address.
    let mut wanted: Vec<(&str, Option<&str>, &str)> = cfg.sources.iter().filter(|s| s.enabled).map(|s| (s.id.as_str(), Some(s.url.trim()), "")).collect();
    wanted.push((OWN, None, &cfg.blocked));
    wanted.push((ALLOWED, None, &cfg.allowed));

    let gone: Vec<String> = state.sources.keys().filter(|id| !wanted.iter().any(|w| w.0 == id.as_str())).cloned().collect();
    for id in gone {
        let _ = std::fs::remove_file(source_file(dir, &id));
        state.sources.remove(&id);
    }
    let every = Duration::hours(cfg.refresh_hours.clamp(1, 720) as i64);
    for (id, url, text) in wanted {
        let old = state.sources.get(id).cloned().unwrap_or_default();
        let now_digest = digest(url.unwrap_or(text));
        let changed = old.digest != now_digest;
        let due = if old.error.is_some() { older(old.tried_at, Duration::minutes(RETRY_MINUTES)) } else { older(old.fetched_at, every) };
        if !(changed || due || force) {
            continue;
        }
        BUSY.store(true, Ordering::SeqCst);
        let result = async {
            let bytes = match url {
                Some(u) => download(u).await?,
                None => text.as_bytes().to_vec(),
            };
            import(bytes, source_file(dir, id), url.is_some()).await
        }
        .await;
        let mut new = match result {
            Ok(s) => {
                if url.is_some() {
                    info!("Blocklist {id}: {} entries", s.entries);
                }
                s
            }
            Err(e) => {
                warn!("Blocklist {id}: {e}");
                // Another address is another list: don't keep blocking what the old one said.
                if changed {
                    let _ = std::fs::remove_file(source_file(dir, id));
                }
                let kept = if changed { SourceState::default() } else { old };
                SourceState { error: Some(e.to_string()), failures: kept.failures + 1, ..kept }
            }
        };
        new.digest = now_digest;
        new.tried_at = Some(Utc::now());
        state.sources.insert(id.to_string(), new);
        save_state(dir, state)?;
    }
    Ok(())
}

async fn download(url: &str) -> anyhow::Result<Vec<u8>> {
    let url = reqwest::Url::parse(url).map_err(|_| anyhow::anyhow!("Its address isn't valid."))?;
    if !crate::net::download_allowed(&url, true) {
        anyhow::bail!("Conduit can't download from that address.");
    }
    let explain = |e: reqwest::Error| anyhow::anyhow!("Couldn't download it: {}", crate::net::error_text(&e));
    let mut resp = crate::net::download_client(&url).await.get(url).send().await.map_err(explain)?;
    if !resp.status().is_success() {
        anyhow::bail!("The server answered {}.", resp.status());
    }
    let mut bytes = Vec::new();
    while let Some(chunk) = resp.chunk().await.map_err(explain)? {
        if bytes.len() + chunk.len() > MAX_DOWNLOAD {
            anyhow::bail!("It's larger than 100 MB, so the download was stopped.");
        }
        bytes.extend_from_slice(&chunk);
    }
    Ok(bytes)
}

/// Plain text, gzip, or the first file in a zip.
fn unpack(bytes: &[u8]) -> anyhow::Result<Box<dyn Read + '_>> {
    if bytes.starts_with(&[0x1f, 0x8b]) {
        return Ok(Box::new(flate2::read::MultiGzDecoder::new(bytes).take(MAX_UNPACKED)));
    }
    if bytes.starts_with(b"PK\x03\x04") {
        let num = |at: usize| bytes.get(at..at + 2).map(|b| u16::from_le_bytes([b[0], b[1]]) as usize);
        let (method, start) = match (num(8), num(26), num(28)) {
            (Some(m), Some(name), Some(extra)) => (m, 30 + name + extra),
            _ => anyhow::bail!("The zip file is damaged."),
        };
        let data = bytes.get(start..).ok_or_else(|| anyhow::anyhow!("The zip file is damaged."))?;
        if method == 8 {
            return Ok(Box::new(flate2::read::DeflateDecoder::new(data).take(MAX_UNPACKED)));
        }
        anyhow::bail!("This kind of zip file isn't supported. Use a text or gzip version of the list.");
    }
    if bytes.starts_with(b"7z\xbc\xaf") || bytes.starts_with(b"Rar!") {
        anyhow::bail!("7z and RAR files aren't supported. Use a text, gzip or zip version of the list.");
    }
    Ok(Box::new(bytes))
}

/// Reads a list and writes it down as `first-last<TAB>name` lines, looking host names up. A name
/// without an address is kept with no range, so a search still finds it.
async fn import(bytes: Vec<u8>, dest: PathBuf, must_have_entries: bool) -> anyhow::Result<SourceState> {
    let tmp = dest.with_extension("part");
    let out = tmp.clone();
    let (mut s, hosts) = tokio::task::spawn_blocking(move || -> anyhow::Result<(SourceState, Vec<String>)> {
        let mut s = SourceState::default();
        let mut hosts = Vec::new();
        let mut reader = BufReader::new(unpack(&bytes)?);
        let mut w = BufWriter::new(std::fs::File::create(&out)?);
        let mut line = Vec::new();
        loop {
            line.clear();
            if (&mut reader).take(64 * 1024).read_until(b'\n', &mut line)? == 0 {
                break;
            }
            match ranges::parse_line(&String::from_utf8_lossy(&line)) {
                Line::Skip => {}
                Line::Bad => s.unreadable += 1,
                Line::Entry(Entry::Host(h), _) => {
                    if hosts.len() < MAX_HOSTS { hosts.push(h) } else { s.hosts_skipped += 1 }
                }
                Line::Entry(e, label) => {
                    if s.entries >= MAX_ENTRIES_PER_SOURCE {
                        drop(w);
                        let _ = std::fs::remove_file(&out);
                        anyhow::bail!("This blocklist has more entries than Conduit will accept (limit: 2,000,000).");
                    }
                    s.entries += 1;
                    writeln!(w, "{}\t{label}", ranges::show(&e))?;
                }
            }
        }
        w.flush()?;
        hosts.sort_unstable();
        hosts.dedup();
        Ok((s, hosts))
    })
    .await??;
    if must_have_entries && s.entries == 0 && hosts.is_empty() {
        let _ = std::fs::remove_file(&tmp);
        anyhow::bail!("Nothing in it looks like an address or host name.");
    }
    s.hosts = hosts.len();
    s.entries += hosts.len();
    let found: Vec<(String, Vec<std::net::IpAddr>)> = futures_util::stream::iter(hosts)
        .map(|h| async move {
            let ips = look_up(&h).await;
            (h, ips)
        })
        .buffer_unordered(32)
        .collect()
        .await;
    let mut lines = String::new();
    for (h, ips) in found {
        if ips.is_empty() {
            s.hosts_without_address += 1;
            lines.push_str(&format!("\t{h}\n"));
        }
        for ip in ips {
            lines.push_str(&format!("{ip}-{ip}\t{h}\n"));
        }
    }
    std::fs::OpenOptions::new().append(true).open(&tmp)?.write_all(lines.as_bytes())?;
    std::fs::rename(&tmp, &dest)?;
    s.fetched_at = Some(Utc::now());
    Ok(s)
}

async fn look_up(host: &str) -> Vec<std::net::IpAddr> {
    let found = tokio::time::timeout(std::time::Duration::from_secs(5), tokio::net::lookup_host((host, 0))).await;
    let mut ips: Vec<_> = match found {
        Ok(Ok(a)) => a.map(|a| a.ip().to_canonical()).filter(|ip| !crate::net::is_never_allowed(*ip)).collect(),
        _ => Vec::new(),
    };
    ips.sort_unstable();
    ips.dedup();
    ips
}

type Merged = (Vec<(u32, u32)>, Vec<(u128, u128)>);

/// Calls `f` with every entry of a kept list: its range, if it has one, and its name.
fn each_entry(path: &Path, mut f: impl FnMut(Option<Entry>, &str)) -> std::io::Result<()> {
    let file = match std::fs::File::open(path) {
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(()),
        other => other?,
    };
    for line in BufReader::new(file).lines() {
        let line = line?;
        let (r, label) = line.split_once('\t').unwrap_or((&line, ""));
        f(ranges::range(r), label);
    }
    Ok(())
}

fn collect(path: &Path, into: &mut Merged) -> std::io::Result<()> {
    each_entry(path, |e, _| match e {
        Some(Entry::V4(a, b)) => into.0.push((a, b)),
        Some(Entry::V6(a, b)) => into.1.push((a, b)),
        _ => {}
    })
}

fn load_combined(path: &Path) -> std::io::Result<Merged> {
    let mut out = Merged::default();
    let file = match std::fs::File::open(path) {
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(out),
        other => other?,
    };
    for line in BufReader::new(file).lines() {
        match line?.split_once(':').and_then(|(_, r)| ranges::range(r)) {
            Some(Entry::V4(a, b)) => out.0.push((a, b)),
            Some(Entry::V6(a, b)) => out.1.push((a, b)),
            _ => {}
        }
    }
    Ok(out)
}

async fn combine_if_changed(cfg: &BlocklistsConfig, dir: &Path, state: &mut State) -> anyhow::Result<()> {
    let inputs = digest(&state.sources.iter().map(|(id, s)| format!("{id} {} {:?};", s.digest, s.fetched_at)).collect::<String>());
    if inputs == state.inputs && combined(dir, false).exists() {
        return Ok(());
    }
    BUSY.store(true, Ordering::SeqCst);
    let ids: Vec<String> = cfg.sources.iter().filter(|s| s.enabled).map(|s| s.id.clone()).chain([OWN.to_string()]).collect();
    let dir2 = dir.to_path_buf();
    let (merged, revision) = tokio::task::spawn_blocking(move || -> anyhow::Result<_> {
        let dir = &dir2;
        let mut all = Merged::default();
        for id in ids {
            collect(&source_file(dir, &id), &mut all)?;
        }
        let mut keep = ranges::home();
        collect(&source_file(dir, ALLOWED), &mut keep)?;
        let v4 = ranges::subtract(&ranges::merge(all.0), &ranges::merge(keep.0));
        let v6 = ranges::subtract(&ranges::merge(all.1), &ranges::merge(keep.1));

        let mut hash = Sha256::new();
        for v4_only in [true, false] {
            let path = combined(dir, v4_only);
            let tmp = path.with_extension("part");
            let mut w = BufWriter::new(std::fs::File::create(&tmp)?);
            let six = v6.iter().filter(|_| !v4_only).map(|r| Entry::V6(r.0, r.1));
            for e in v4.iter().map(|r| Entry::V4(r.0, r.1)).chain(six) {
                let line = format!("conduit:{}\n", ranges::show(&e));
                if !v4_only {
                    hash.update(line.as_bytes());
                }
                w.write_all(line.as_bytes())?;
            }
            w.flush()?;
            std::fs::rename(&tmp, &path)?;
        }
        Ok(((v4, v6), hex(&hash.finalize())))
    })
    .await??;
    state.ranges = merged.0.len() + merged.1.len();
    state.v4_percent = v4_percent(&merged.0);
    state.updated_at = Some(Utc::now());
    state.inputs = inputs;
    if state.revision != revision {
        info!("Combined blocklist: {} ranges", state.ranges);
    }
    state.revision = revision;
    save_state(dir, state)
}

/// How much of the public IPv4 internet a list covers. Lists often include ranges nobody can have
/// (multicast, reserved), which would make it look like far more than it is.
fn v4_percent(blocked: &[(u32, u32)]) -> f64 {
    let mut unused = ranges::home().0;
    unused.extend([(0, 0x00ff_ffff), (0xe000_0000, u32::MAX)]);
    let unused = ranges::merge(unused);
    let size = |r: &[(u32, u32)]| r.iter().map(|(a, b)| (b - a) as f64 + 1.0).sum::<f64>();
    100.0 * size(&ranges::subtract(blocked, &unused)) / (2f64.powi(32) - size(&unused))
}

/// The hosted list's address for fetchers.
pub fn list_url(cfg: &BlocklistsConfig, key: &str, v4_only: bool) -> Option<String> {
    let base = cfg.conduit_url.trim().trim_end_matches('/');
    (!base.is_empty()).then(|| format!("{base}/api/blocklist/{key}/{}", if v4_only { "ipv4.p2p" } else { "all.p2p" }))
}

async fn push(cfg: &BlocklistsConfig, dir: &Path, key: &str, pool: &Arc<FetcherPool>, state: &mut State, force: bool) -> anyhow::Result<()> {
    let on = cfg.enabled && state.ranges > 0;
    let url = list_url(cfg, key, false).unwrap_or_default();
    let revision = digest(&format!("{} {url}", state.revision));
    let clients = pool.list_clients();
    let known = state.nodes.len();
    state.nodes.retain(|name, _| clients.iter().any(|c| c.node_name() == name));
    if state.nodes.len() != known {
        save_state(dir, state)?;
    }
    let mut list: Option<Merged> = None;
    for client in clients {
        let name = client.node_name().to_string();
        let wanted = on && !cfg.skip_nodes.contains(&name);
        let old = state.nodes.get(&name).cloned().unwrap_or_default();
        let retry = older(old.tried_at, if old.unsupported { Duration::hours(24) } else { Duration::minutes(RETRY_MINUTES) });
        if wanted && !force && ((old.error.is_none() && old.revision == revision) || (old.error.is_some() && !retry && old.revision == revision)) {
            continue;
        }
        if !wanted {
            // Never got it, so there's nothing to take away.
            if old.applied_at.is_none() {
                if state.nodes.remove(&name).is_some() {
                    save_state(dir, state)?;
                }
                continue;
            }
            if old.error.is_some() && !retry && !force {
                continue;
            }
        }
        BUSY.store(true, Ordering::SeqCst);
        let pushed = dir.join(format!("pushed-{}.p2p", digest(&name)));
        let keep_copy = client.client_type() == RetrieverClientType::QBittorrent;
        if wanted && list.is_none() {
            list = Some(load_combined(&combined(dir, false))?);
        }
        let (previous_v4, previous_v6) = if keep_copy { load_combined(&pushed)? } else { Merged::default() };
        let (v4, v6) = list.clone().filter(|_| wanted).unwrap_or_default();
        let hosted = HostedBlocklist { enabled: wanted, url: url.clone(), url_v4: list_url(cfg, key, true).unwrap_or_default(), v4, v6, previous_v4, previous_v6 };
        let result = tokio::time::timeout(std::time::Duration::from_secs(300), client.apply_blocklist(&hosted))
            .await
            .unwrap_or_else(|_| Err(anyhow::anyhow!("It took longer than five minutes.")));
        let mut new = NodeState { revision: revision.clone(), tried_at: Some(Utc::now()), ..old.clone() };
        match result {
            Ok(_) if !wanted => {
                info!("Blocklist taken off {name}");
                let _ = std::fs::remove_file(&pushed);
                state.nodes.remove(&name);
                save_state(dir, state)?;
                continue;
            }
            Ok(rules) => {
                info!("Blocklist on {name}: {rules} ranges");
                if keep_copy {
                    std::fs::copy(combined(dir, false), &pushed)?;
                }
                new = NodeState { applied_at: new.tried_at, rules, error: None, unsupported: false, failures: 0, ..new };
            }
            Err(e) => {
                warn!("Blocklist on {name}: {e}");
                new.unsupported = crate::api::op_error::is_unsupported(&e);
                new.error = Some(e.to_string());
                new.failures += 1;
            }
        }
        state.nodes.insert(name, new);
        save_state(dir, state)?;
    }
    Ok(())
}

#[derive(Debug, Clone, Serialize, ToSchema)]
pub struct Match {
    /// The list's id, or `own` for your own entries.
    pub source: String,
    /// `first-last`; empty for a host name without an address.
    pub range: String,
    pub name: String,
}

#[derive(Debug, Clone, Serialize, ToSchema)]
pub struct AddressCheck {
    pub address: String,
    pub blocked: bool,
}

#[derive(Debug, Clone, Default, Serialize, ToSchema)]
pub struct SearchResult {
    /// The address searched for, or those of the host name, and whether fetchers are told to block
    /// them. Empty when the search was for a word.
    pub addresses: Vec<AddressCheck>,
    /// At most 200.
    pub matches: Vec<Match>,
    pub total: usize,
}

/// Finds an address or range (every entry that covers or touches it), a host name (by name, and
/// by its addresses), or a word in the entries' names.
pub async fn search(cfg: BlocklistsConfig, dir: PathBuf, query: &str) -> anyhow::Result<SearchResult> {
    let q = query.trim().to_lowercase();
    let mut look_for: Vec<Entry> = ranges::range(&q).into_iter().collect();
    let word = look_for.is_empty();
    if ranges::host(&q).is_some() && word {
        look_for = look_up(&q).await.into_iter().filter_map(|ip| ranges::address(&ip.to_string())).collect();
    }
    tokio::task::spawn_blocking(move || {
        let mut out = SearchResult::default();
        for id in cfg.sources.iter().filter(|s| s.enabled).map(|s| s.id.as_str()).chain([OWN]) {
            each_entry(&source_file(&dir, id), |e, name| {
                let hit = match &e {
                    Some(Entry::V4(a, b)) => look_for.iter().any(|l| matches!(l, Entry::V4(x, y) if x <= b && y >= a)),
                    Some(Entry::V6(a, b)) => look_for.iter().any(|l| matches!(l, Entry::V6(x, y) if x <= b && y >= a)),
                    _ => false,
                };
                if hit || (word && name.to_lowercase().contains(&q)) {
                    out.total += 1;
                    if out.matches.len() < SEARCH_LIMIT {
                        out.matches.push(Match { source: id.to_string(), range: e.as_ref().map(ranges::show).unwrap_or_default(), name: name.to_string() });
                    }
                }
            })?;
        }
        if !look_for.is_empty() {
            let list = load_combined(&combined(&dir, false))?;
            for l in &look_for {
                let (address, blocked) = match l {
                    Entry::V4(a, b) if a == b => (std::net::Ipv4Addr::from(*a).to_string(), ranges::contains(&list.0, *a)),
                    Entry::V6(a, b) if a == b => (std::net::Ipv6Addr::from(*a).to_string(), ranges::contains(&list.1, *a)),
                    _ => continue,
                };
                out.addresses.push(AddressCheck { address, blocked });
            }
        }
        Ok(out)
    })
    .await?
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::BlocklistSource;
    use axum::{routing::get, Router};

    #[tokio::test]
    async fn lists_are_merged_searched_and_kept_when_a_download_fails() {
        use std::sync::atomic::AtomicBool;
        static DOWN: AtomicBool = AtomicBool::new(false);
        let gz = {
            let mut e = flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::fast());
            e.write_all(b"# comment\nBad Dogs:1.2.3.0-1.2.3.255\nHome:192.168.0.0-192.168.255.255\n").unwrap();
            e.finish().unwrap()
        };
        let app = Router::new()
            .route("/a.gz", get(move || async move { if DOWN.load(Ordering::SeqCst) { Err(axum::http::StatusCode::BAD_GATEWAY) } else { Ok(gz) } }))
            .route("/b", get(|| async { "1.2.4.0/24 ; next door\n2001:db8::/64\n5.5.5.5\n" }))
            .route("/moved", get(|| async { axum::response::Redirect::temporary("/b") }))
            .route("/page", get(|| async { "<html><body>Sign in</body></html>" }));
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let base = format!("http://{}", listener.local_addr().unwrap());
        tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });

        let tmp = tempfile::tempdir().unwrap();
        let dir = tmp.path();
        let source = |id: &str, path: &str| BlocklistSource { id: id.into(), name: id.into(), url: format!("{base}{path}"), enabled: true };
        let mut cfg = BlocklistsConfig {
            enabled: true,
            sources: vec![source("a", "/a.gz"), source("b", "/moved"), source("c", "/page")],
            blocked: "9.9.9.9 a stray\nno-such-name.invalid".into(),
            allowed: "1.2.3.7".into(),
            ..Default::default()
        };
        let mut state = State::default();
        let run = async |cfg: &BlocklistsConfig, state: &mut State, force: bool| {
            update_sources(cfg, dir, state, force).await.unwrap();
            combine_if_changed(cfg, dir, state).await.unwrap();
            std::fs::read_to_string(combined(dir, false)).unwrap()
        };
        // Neighbours are joined, the allowed address is left out, and home addresses never block.
        let all = "conduit:1.2.3.0-1.2.3.6\nconduit:1.2.3.8-1.2.4.255\nconduit:5.5.5.5-5.5.5.5\nconduit:9.9.9.9-9.9.9.9\nconduit:2001:db8::-2001:db8::ffff:ffff:ffff:ffff\n";
        assert_eq!(run(&cfg, &mut state, false).await, all);
        assert_eq!(std::fs::read_to_string(combined(dir, true)).unwrap(), all.rsplit_once("conduit:2001").unwrap().0);
        assert!(state.v4_percent > 0.0 && state.v4_percent < 0.001);
        assert!((v4_percent(&[(0, u32::MAX)]) - 100.0).abs() < 1e-9 && v4_percent(&[(0xe000_0000, u32::MAX)]) == 0.0);
        assert_eq!((state.ranges, state.sources["a"].entries, state.sources[OWN].hosts_without_address), (5, 2, 1));
        assert!(state.sources["c"].error.as_deref().unwrap().contains("looks like an address"));

        // A later failure keeps the copy from before.
        DOWN.store(true, Ordering::SeqCst);
        assert_eq!(run(&cfg, &mut state, true).await, all);
        assert_eq!((state.sources["a"].failures, state.sources["a"].entries), (1, 2));
        assert_eq!(load_state(dir).sources["a"].failures, 1);

        let find = async |q: &str| search(cfg.clone(), dir.to_path_buf(), q).await.unwrap();
        let r = find("1.2.3.7").await;
        assert!(!r.addresses[0].blocked, "it's in a list, but allowed");
        assert_eq!((r.total, r.matches[0].source.as_str(), r.matches[0].name.as_str()), (1, "a", "Bad Dogs"));
        assert!(find("1.2.3.8").await.addresses[0].blocked);
        assert!(find("2001:db8::5").await.addresses[0].blocked);
        assert_eq!(find("1.2.0.0/16").await.total, 2);
        assert_eq!(find("bad dog").await.total, 1);
        assert_eq!(find("no-such-name.invalid").await.matches[0].range, "");
        assert_eq!(find("8.8.8.8").await.total, 0);

        // Taking a list out takes its entries out.
        cfg.sources.remove(0);
        assert!(!run(&cfg, &mut state, false).await.contains("1.2.3."));
        assert!(!state.sources.contains_key("a"));
    }

    #[test]
    fn zip_files_are_unpacked() {
        let mut e = flate2::write::DeflateEncoder::new(Vec::new(), flate2::Compression::fast());
        e.write_all(b"1.2.3.4\n").unwrap();
        let mut zip = b"PK\x03\x04\x14\0\0\0\x08\0".to_vec();
        zip.resize(26, 0);
        zip.extend([5, 0, 2, 0]);
        zip.extend(b"a.txt\0\0");
        zip.extend(e.finish().unwrap());
        zip.extend(b"PK\x01\x02 the rest");
        let mut s = String::new();
        unpack(&zip).unwrap().read_to_string(&mut s).unwrap();
        assert_eq!(s, "1.2.3.4\n");
        assert!(unpack(b"7z\xbc\xaf\x27\x1c").is_err());
    }

    #[tokio::test]
    async fn lists_can_be_hosted_on_the_home_network() {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let port = listener.local_addr().unwrap().port();
        let app = axum::Router::new().route("/list.p2p", axum::routing::get(|| async { "1.2.3.4" }));
        tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
        for host in ["127.0.0.1", "localhost"] {
            assert_eq!(download(&format!("http://{host}:{port}/list.p2p")).await.unwrap(), b"1.2.3.4", "{host}");
        }
        assert!(download("http://169.254.169.254/list.p2p").await.unwrap_err().to_string().contains("can't download"));
    }
}
