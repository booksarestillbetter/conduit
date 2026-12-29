//! Outbound HTTP with guard rails.
//!
//! Every client Conduit builds for the outside world goes through [`client_builder`], which
//! adds two protections:
//!
//! * **Address checks after DNS.** A name is resolved first, and addresses that are never a
//!   real integration (link-local such as the cloud metadata service `169.254.169.254`,
//!   "unspecified", multicast, broadcast) are dropped, including when written as IPv4-mapped
//!   IPv6 (`::ffff:169.254.169.254`), which Rust's own `Ipv6Addr` checks don't catch. Home
//!   network and loopback addresses stay allowed: Sonarr, Radarr and Plex live there.
//! * **Same-origin redirects only.** reqwest drops `Authorization` on a cross-host redirect, but
//!   not custom headers such as `X-Plex-Token`, `X-Api-Key` or `X-Conduit-Secret`. Conduit
//!   only follows a redirect to the same scheme, host and port (or from `http` to `https` on
//!   the same host); anything else comes back as the 3xx response.
//!
//! Posters are fetched for any signed-in viewer, so [`poster_client`] is stricter: private and
//! loopback addresses are allowed only for hosts that are configured as Arr or Plex servers.

use std::collections::HashSet;
use std::net::{IpAddr, Ipv4Addr, Ipv6Addr, SocketAddr};
use std::sync::{Arc, OnceLock};

use parking_lot::RwLock;
use reqwest::dns::{Addrs, Name, Resolve, Resolving};

/// The IPv4 address inside an IPv4-mapped (`::ffff:a.b.c.d`) or IPv4-compatible IPv6 address.
fn embedded_v4(v6: &Ipv6Addr) -> Option<Ipv4Addr> {
    v6.to_ipv4_mapped()
}

/// Addresses no integration ever lives at: link-local (including cloud metadata), unspecified,
/// broadcast and multicast, plus the AWS IPv6 metadata address.
pub fn is_never_allowed(ip: IpAddr) -> bool {
    match ip {
        IpAddr::V4(v4) => v4.is_link_local() || v4.is_unspecified() || v4.is_broadcast() || v4.is_multicast(),
        IpAddr::V6(v6) => {
            if let Some(v4) = embedded_v4(&v6) {
                return is_never_allowed(IpAddr::V4(v4));
            }
            v6.is_unicast_link_local()
                || v6.is_unspecified()
                || v6.is_multicast()
                || v6 == Ipv6Addr::new(0xfd00, 0xec2, 0, 0, 0, 0, 0, 0x254)
        }
    }
}

/// Loopback, private, shared (CGNAT), link-local and unique-local addresses.
pub fn is_private(ip: IpAddr) -> bool {
    match ip {
        IpAddr::V4(v4) => {
            let o = v4.octets();
            v4.is_loopback()
                || v4.is_private()
                || v4.is_link_local()
                || v4.is_unspecified()
                || v4.is_broadcast()
                || (o[0] == 100 && (o[1] & 0xc0) == 64)
        }
        IpAddr::V6(v6) => {
            if let Some(v4) = embedded_v4(&v6) {
                return is_private(IpAddr::V4(v4));
            }
            v6.is_loopback() || v6.is_unicast_link_local() || v6.is_unique_local() || v6.is_unspecified()
        }
    }
}

/// Host names (lowercase) the poster client may resolve to a private address: the configured
/// Arr and Plex servers. Kept up to date by the poster route.
static LOCAL_HOSTS: OnceLock<RwLock<HashSet<String>>> = OnceLock::new();

fn local_hosts() -> &'static RwLock<HashSet<String>> {
    LOCAL_HOSTS.get_or_init(|| RwLock::new(HashSet::new()))
}

pub fn set_local_hosts(hosts: HashSet<String>) {
    *local_hosts().write() = hosts;
}

struct GuardedResolver {
    allow_private: bool,
    /// Let the configured Arr and Plex servers through even when private addresses aren't allowed.
    allow_local_hosts: bool,
}

impl Resolve for GuardedResolver {
    fn resolve(&self, name: Name) -> Resolving {
        let allow_private = self.allow_private;
        let allow_local_hosts = self.allow_local_hosts;
        Box::pin(async move {
            let host = name.as_str().to_ascii_lowercase();
            let private_ok = allow_private || (allow_local_hosts && local_hosts().read().contains(&host));
            let addrs: Vec<SocketAddr> = tokio::net::lookup_host((host.as_str(), 0))
                .await?
                .filter(|a| !is_never_allowed(a.ip()) && (private_ok || !is_private(a.ip())))
                .collect();
            if addrs.is_empty() {
                return Err(format!("{host} resolves only to addresses Conduit won't connect to").into());
            }
            Ok(Box::new(addrs.into_iter()) as Addrs)
        })
    }
}

fn same_origin(a: &reqwest::Url, b: &reqwest::Url) -> bool {
    a.scheme() == b.scheme() && a.host_str() == b.host_str() && a.port_or_known_default() == b.port_or_known_default()
}

/// Same origin, or http→https on the same host between the standard ports (80 → 443), so a
/// redirect can't be used to reach another port on that host.
fn redirect_allowed(prev: &reqwest::Url, next: &reqwest::Url) -> bool {
    let upgrade = prev.scheme() == "http"
        && next.scheme() == "https"
        && prev.host_str() == next.host_str()
        && prev.port_or_known_default() == Some(80)
        && next.port_or_known_default() == Some(443);
    same_origin(prev, next) || upgrade
}

/// Follows up to 5 redirects that stay on the same origin (or upgrade http→https on the same
/// host). Literal IP targets are checked like resolved ones.
fn redirect_policy(allow_private: bool) -> reqwest::redirect::Policy {
    reqwest::redirect::Policy::custom(move |attempt| {
        if attempt.previous().len() >= 5 {
            return attempt.stop();
        }
        let next = attempt.url().clone();
        let Some(prev) = attempt.previous().last().cloned() else {
            return attempt.stop();
        };
        if !redirect_allowed(&prev, &next) {
            return attempt.stop();
        }
        if let Some(ip) = next.host_str().and_then(|h| h.trim_matches(['[', ']']).parse::<IpAddr>().ok()) {
            if is_never_allowed(ip) || (!allow_private && is_private(ip)) {
                return attempt.stop();
            }
        }
        attempt.follow()
    })
}

/// A shared client for the given overall timeout (connect timeout 5 s), so calls reuse pooled
/// connections (and TLS sessions) instead of building a client, and handshaking, every time.
/// One client per distinct timeout; there are only a handful.
pub fn pooled(timeout: std::time::Duration) -> reqwest::Client {
    static CLIENTS: OnceLock<parking_lot::Mutex<std::collections::HashMap<std::time::Duration, reqwest::Client>>> = OnceLock::new();
    let map = CLIENTS.get_or_init(Default::default);
    if let Some(c) = map.lock().get(&timeout) {
        return c.clone();
    }
    let client = client_builder()
        .timeout(timeout)
        .connect_timeout(std::time::Duration::from_secs(5))
        .pool_max_idle_per_host(8)
        .build()
        .unwrap_or_default();
    map.lock().entry(timeout).or_insert(client).clone()
}

/// A client builder with the guarded resolver, the same-origin redirect policy, Conduit's
/// User-Agent and a 15 s default timeout. Use this instead of `reqwest::Client::builder()`.
pub fn client_builder() -> reqwest::ClientBuilder {
    reqwest::Client::builder()
        .dns_resolver(Arc::new(GuardedResolver { allow_private: true, allow_local_hosts: true }))
        .redirect(redirect_policy(true))
        .user_agent(concat!("Conduit/", env!("CARGO_PKG_VERSION")))
        .timeout(std::time::Duration::from_secs(15))
}

fn literal_ip(url: &reqwest::Url) -> Option<IpAddr> {
    url.host_str().and_then(|h| h.trim_matches(['[', ']']).parse().ok())
}

/// Whether a download may go to this address. reqwest never passes an address written as an IP to
/// the resolver, so those are checked here, for the first request as well as for redirects.
pub fn download_allowed(url: &reqwest::Url, allow_private: bool) -> bool {
    matches!(url.scheme(), "http" | "https") && !literal_ip(url).is_some_and(|ip| is_never_allowed(ip) || (!allow_private && is_private(ip)))
}

/// Whether the address is on the home network, by IP or by name.
async fn is_local(url: &reqwest::Url) -> bool {
    if let Some(ip) = literal_ip(url) {
        return is_private(ip);
    }
    let Some(host) = url.host_str() else { return false };
    let Ok(addrs) = tokio::net::lookup_host((host, 0)).await else { return false };
    let mut addrs = addrs.peekable();
    addrs.peek().is_some() && addrs.all(|a| is_private(a.ip()))
}

fn build_download_client(allow_private: bool) -> reqwest::Client {
    reqwest::Client::builder()
        .dns_resolver(Arc::new(GuardedResolver { allow_private, allow_local_hosts: false }))
        .redirect(reqwest::redirect::Policy::custom(move |attempt| {
            if attempt.previous().len() >= 8 || !download_allowed(attempt.url(), allow_private) {
                attempt.stop()
            } else {
                attempt.follow()
            }
        }))
        .user_agent(concat!("Conduit/", env!("CARGO_PKG_VERSION")))
        .timeout(std::time::Duration::from_secs(180))
        .connect_timeout(std::time::Duration::from_secs(10))
        .build()
        .expect("failed to build the download HTTP client")
}

/// The client for downloading a file such as a blocklist from an address an admin entered. Nothing
/// secret is sent along, so unlike the others it follows redirects to other hosts, which download
/// sites depend on. An address on the home network is fine, but a public site can't redirect
/// Conduit into the home network. Check the address with [`download_allowed`] first.
pub async fn download_client(url: &reqwest::Url) -> &'static reqwest::Client {
    static PUBLIC: OnceLock<reqwest::Client> = OnceLock::new();
    static LOCAL: OnceLock<reqwest::Client> = OnceLock::new();
    if is_local(url).await {
        LOCAL.get_or_init(|| build_download_client(true))
    } else {
        PUBLIC.get_or_init(|| build_download_client(false))
    }
}

/// Client for poster images: private addresses only for configured Arr/Plex host names.
pub fn poster_client() -> &'static reqwest::Client {
    static CLIENT: OnceLock<reqwest::Client> = OnceLock::new();
    CLIENT.get_or_init(|| {
        reqwest::Client::builder()
            .dns_resolver(Arc::new(GuardedResolver { allow_private: false, allow_local_hosts: true }))
            .redirect(redirect_policy(false))
            .user_agent(concat!("Conduit/", env!("CARGO_PKG_VERSION")))
            .timeout(std::time::Duration::from_secs(8))
            .pool_max_idle_per_host(8)
            .build()
            .expect("failed to build the poster HTTP client")
    })
}

/// Replaces an absolute URL's query string values for logging, so tokens and webhook keys in
/// URLs don't end up in logs. Keeps scheme, host and path.
pub fn redact_url(raw: &str) -> String {
    match reqwest::Url::parse(raw) {
        Ok(mut u) => {
            let _ = u.set_password(None);
            let _ = u.set_username("");
            u.set_query(None);
            // Discord/Mattermost/Slack-style webhook URLs carry the secret in the path.
            let segs: Vec<String> = u.path_segments().map(|s| s.map(str::to_string).collect()).unwrap_or_default();
            if segs.iter().any(|s| s == "webhooks" || s == "hooks") {
                let kept: Vec<&str> = segs.iter().take_while(|s| *s != "webhooks" && *s != "hooks").map(String::as_str).collect();
                let label = if segs.iter().any(|s| s == "webhooks") { "webhooks" } else { "hooks" };
                u.set_path(&format!("{}/{}/hidden", kept.join("/"), label));
            }
            u.to_string()
        }
        Err(_) => "(invalid URL)".to_string(),
    }
}

/// The text of a reqwest error with its URL redacted (it may carry a token or webhook key).
pub fn error_text(e: &reqwest::Error) -> String {
    let mut text = e.to_string();
    if let Some(url) = e.url() {
        text = text.replace(url.as_str(), &redact_url(url.as_str()));
    }
    text
}

#[cfg(test)]
mod tests {
    #[test]
    fn redirects_stay_on_the_same_server() {
        let u = |s: &str| reqwest::Url::parse(s).unwrap();
        assert!(super::redirect_allowed(&u("http://h.example/a"), &u("https://h.example/b")));
        assert!(super::redirect_allowed(&u("http://h.example:8989/a"), &u("http://h.example:8989/b")));
        assert!(!super::redirect_allowed(&u("http://h.example:8989/a"), &u("https://h.example:9999/b")));
        assert!(!super::redirect_allowed(&u("http://h.example/a"), &u("https://h.example:8443/b")));
        assert!(!super::redirect_allowed(&u("https://h.example/a"), &u("https://other.example/b")));
    }

    use super::*;

    #[test]
    fn mapped_metadata_addresses_are_blocked() {
        for ip in ["169.254.169.254", "::ffff:169.254.169.254", "0.0.0.0", "::", "fe80::1", "fd00:ec2::254", "224.0.0.1"] {
            assert!(is_never_allowed(ip.parse().unwrap()), "{ip}");
        }
        for ip in ["192.168.1.10", "10.0.0.5", "127.0.0.1", "8.8.8.8", "::ffff:192.168.1.10"] {
            assert!(!is_never_allowed(ip.parse().unwrap()), "{ip}");
        }
        assert!(is_private("::ffff:127.0.0.1".parse().unwrap()));
        assert!(is_private("100.64.1.1".parse().unwrap()));
        assert!(!is_private("1.1.1.1".parse().unwrap()));
    }

    #[tokio::test]
    async fn downloads_may_be_local_but_public_sites_cant_lead_there() {
        let u = |s: &str| reqwest::Url::parse(s).unwrap();
        for public in ["https://mirror.example.org/list.gz", "http://1.1.1.1/list.p2p"] {
            assert!(download_allowed(&u(public), false) && download_allowed(&u(public), true), "{public}");
        }
        for local in ["http://127.0.0.1:42420/list", "http://10.0.0.5/list", "http://192.168.1.5/list", "http://[::ffff:127.0.0.1]/list"] {
            assert!(download_allowed(&u(local), true) && !download_allowed(&u(local), false), "{local}");
            assert!(is_local(&u(local)).await, "{local}");
        }
        for never in ["file:///etc/passwd", "http://169.254.169.254/latest/meta-data", "http://0.0.0.0/list"] {
            assert!(!download_allowed(&u(never), true), "{never}");
        }
        assert!(is_local(&u("http://localhost/list")).await);
        assert!(!is_local(&u("http://1.1.1.1/list")).await);
    }

    /// The client for public lists never connects to a local name either, which is where a redirect could point.
    #[tokio::test]
    async fn the_public_client_refuses_local_names() {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let port = listener.local_addr().unwrap().port();
        let app = axum::Router::new().route("/l", axum::routing::get(|| async { "hi" }));
        tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
        let url = format!("http://localhost:{port}/l");
        assert!(build_download_client(true).get(&url).send().await.unwrap().status().is_success());
        assert!(build_download_client(false).get(&url).send().await.is_err());
    }

    #[test]
    fn urls_are_redacted_for_logs() {
        assert_eq!(redact_url("https://discord.com/api/webhooks/123/secret"), "https://discord.com/api/webhooks/hidden");
        assert_eq!(redact_url("https://mm.example.com/hooks/abc"), "https://mm.example.com/hooks/hidden");
        assert_eq!(redact_url("http://plex.lan:32400/library?X-Plex-Token=t"), "http://plex.lan:32400/library");
    }
}
