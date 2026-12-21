// src/engines/file_sync.rs
use crate::config::ConfigManager;
use crate::db::Database;
use crate::engines::registry::{heartbeat_sleep, TaskHandle};
use crate::notify::NotificationManager;
use std::path::{Path, PathBuf};
use std::time::Duration;
use tokio::process::Command;
use tracing::{debug, error, info, warn};
use walkdir::WalkDir;

/// A same-directory, hidden staging name for `target`. Copies/moves land here first and are
/// only renamed into `target` once complete — `rename` within the same directory is atomic, so
/// a killed process or interrupted copy can never leave a partial file at `target` for the
/// `target.exists()` "already synced" check to be fooled by.
pub const ALLOWED_SYNC_EXECUTABLES: &[&str] = &["cp", "rsync", "ln", "mv", "rclone"];

/// Checks that `cmd` is one of the allowed copy programs, named on its own (not as a path), with
/// only flags that copy, link or report. Anything else — a path to some other program that happens
/// to be called `cp`, a positional argument, or a flag that runs another command (`rsync -e`,
/// `--rsh`, `--rsync-path`, rclone's `--config`) — is refused. Conduit adds `--` and the two paths
/// itself, so the command never takes paths of its own.
pub fn validate_sync_cmd(cmd: &str) -> Result<(), String> {
    validate_copy_command(cmd, ALLOWED_SYNC_EXECUTABLES)
}

/// The rules behind [`validate_sync_cmd`], with the allowed programs as a parameter so the
/// copy2queue `post_cmd` (which may not use rclone) can share them.
pub fn validate_copy_command(cmd: &str, allowed: &[&str]) -> Result<(), String> {
    let mut parts = cmd.split_whitespace();
    let Some(bin) = parts.next() else {
        return Ok(());
    };
    if bin.contains('/') || bin.contains('\\') {
        return Err(format!("Name the program on its own ('{}'), not a path to it", Path::new(bin).file_name().and_then(|s| s.to_str()).unwrap_or(bin)));
    }
    if !allowed.contains(&bin) {
        return Err(format!("'{}' isn't an allowed copy program; use one of: {}", bin, allowed.join(", ")));
    }
    let (short, long): (&str, &[&str]) = match bin {
        "cp" => ("alrRvpfnuPdHx", &["archive", "link", "recursive", "verbose", "force", "no-clobber", "update", "preserve", "preserve=*", "reflink", "reflink=*", "sparse=*", "no-dereference", "one-file-system"]),
        "ln" => ("sfvnrT", &["symbolic", "force", "verbose", "relative", "no-dereference"]),
        "mv" => ("fvnu", &["force", "verbose", "no-clobber", "update"]),
        "rsync" => ("avrlptgoDHhPzucWxSAXiqI", &["archive", "verbose", "recursive", "links", "hard-links", "perms", "times", "group", "owner", "devices", "specials", "partial", "progress", "inplace", "whole-file", "checksum", "human-readable", "compress", "no-compress", "size-only", "update", "mkpath", "one-file-system", "sparse", "acls", "xattrs", "itemize-changes", "quiet", "ignore-times", "append-verify", "info=*", "chmod=*", "bwlimit=*"]),
        "rclone" => ("vPq", &["verbose", "progress", "quiet", "fast-list", "ignore-existing", "no-traverse", "checksum", "size-only", "update", "transfers=*", "checkers=*", "bwlimit=*", "stats=*", "stats-one-line", "log-level=*"]),
        _ => ("", &[]),
    };
    let mut first = true;
    for arg in parts {
        // rclone's first word after the program is its subcommand.
        if bin == "rclone" && first {
            first = false;
            if ["copy", "copyto", "move", "moveto"].contains(&arg) {
                continue;
            }
            return Err(format!("rclone '{}' isn't allowed; use copy, copyto, move or moveto", arg));
        }
        first = false;
        if let Some(name) = arg.strip_prefix("--") {
            let ok = long.iter().any(|pat| match pat.strip_suffix('*') {
                Some(prefix) => name.starts_with(prefix) && name.len() > prefix.len(),
                None => name == *pat,
            });
            if !ok {
                return Err(format!("The {} option '{}' isn't allowed here", bin, arg));
            }
        } else if let Some(letters) = arg.strip_prefix('-') {
            if letters.is_empty() || !letters.chars().all(|c| short.contains(c)) {
                return Err(format!("The {} option '{}' isn't allowed here", bin, arg));
            }
        } else {
            return Err(format!("'{}' isn't allowed: give only options, Conduit adds the paths", arg));
        }
    }
    Ok(())
}

fn is_native_hardlink_cmd(cmd: &str) -> bool {
    let parts: Vec<&str> = cmd.split_whitespace().collect();
    if parts.is_empty() {
        return true;
    }
    let exe = Path::new(parts[0])
        .file_name()
        .and_then(|s| s.to_str())
        .unwrap_or("");
    if exe != "cp" {
        return false;
    }
    let mut has_link_flag = false;
    for arg in &parts[1..] {
        if *arg == "--link" {
            has_link_flag = true;
            continue;
        }
        if !arg.starts_with('-') || arg.starts_with("--") {
            return false;
        }
        for ch in arg[1..].chars() {
            match ch {
                'l' => has_link_flag = true,
                'a' | 'v' | 'r' | 'R' | 'f' | 'n' | 'p' => {}
                _ => return false,
            }
        }
    }
    has_link_flag
}

fn hard_link_or_copy_sync(src: &Path, dest: &Path) -> std::io::Result<()> {
    if let Some(parent) = dest.parent() {
        std::fs::create_dir_all(parent)?;
    }
    // symlink_metadata also sees a dangling symlink, which exists() misses.
    if dest.symlink_metadata().is_ok() {
        let _ = std::fs::remove_file(dest);
    }
    match std::fs::hard_link(src, dest) {
        Ok(()) => Ok(()),
        Err(e)
            if e.kind() == std::io::ErrorKind::CrossesDevices
                || e.raw_os_error() == Some(18)
                || e.kind() == std::io::ErrorKind::Unsupported =>
        {
            std::fs::copy(src, dest).map(|_| ())
        }
        Err(e) => Err(e),
    }
}

/// Native Rust fast-path for `cp -al` / default sync: hard-links files (and
/// directory trees recursively) without spawning an external subprocess,
/// falling back to `std::fs::copy` on cross-device (`EXDEV`) errors.
pub async fn sync_path_native(src: &Path, staging_dest: &Path) -> std::io::Result<()> {
    let src_owned = src.to_path_buf();
    let dest_owned = staging_dest.to_path_buf();
    tokio::task::spawn_blocking(move || {
        let meta = std::fs::symlink_metadata(&src_owned)?;
        // A download that is itself a symlink could point anywhere on the host: never copy through it.
        if meta.file_type().is_symlink() {
            return Err(std::io::Error::new(std::io::ErrorKind::InvalidInput, format!("{} is a symlink; not copying it", src_owned.display())));
        }
        if meta.is_dir() {
            if dest_owned.exists() {
                let _ = std::fs::remove_dir_all(&dest_owned);
            }
            std::fs::create_dir_all(&dest_owned)?;
            for entry in walkdir::WalkDir::new(&src_owned) {
                let entry = entry.map_err(std::io::Error::other)?;
                let rel = entry
                    .path()
                    .strip_prefix(&src_owned)
                    .map_err(std::io::Error::other)?;
                if rel.as_os_str().is_empty() {
                    continue;
                }
                let target = dest_owned.join(rel);
                // A symlink inside a download could point anywhere on the host; copying through
                // it would put that file in the queue. Skip links.
                if entry.path_is_symlink() || entry.file_type().is_symlink() {
                    continue;
                }
                if entry.file_type().is_dir() {
                    std::fs::create_dir_all(&target)?;
                } else {
                    hard_link_or_copy_sync(entry.path(), &target)?;
                }
            }
            Ok(())
        } else {
            hard_link_or_copy_sync(&src_owned, &dest_owned)
        }
    })
    .await
    .map_err(std::io::Error::other)?
}

async fn run_sync_command(
    cmd: &str,
    src: &Path,
    staging_dest: &Path,
) -> std::io::Result<bool> {
    validate_sync_cmd(cmd)
        .map_err(|msg| std::io::Error::new(std::io::ErrorKind::PermissionDenied, msg))?;
    if is_native_hardlink_cmd(cmd) {
        sync_path_native(src, staging_dest).await?;
        return Ok(true);
    }
    let cmd_parts: Vec<&str> = cmd.split_whitespace().collect();
    let status = Command::new(cmd_parts[0])
        .args(&cmd_parts[1..])
        .arg("--")
        .arg(src)
        .arg(staging_dest)
        .status()
        .await?;
    Ok(status.success())
}

fn staging_path_for(target: &Path) -> PathBuf {
    let file_name = target.file_name().and_then(|f| f.to_str()).unwrap_or("file");
    target.with_file_name(format!(".conduit-sync-{}", file_name))
}

/// Renames a completed staging copy into place. On failure the staging file is deliberately
/// left where it is rather than deleted — for the `delete_source_after_move` (`mv`) path the
/// original source is already gone at this point, so removing the staging copy too would lose
/// the file outright; leaving it lets an operator recover it from the hidden `.conduit-sync-*` name.
async fn finalize_staged_copy(staging: &Path, target: &Path) -> std::io::Result<()> {
    tokio::fs::rename(staging, target).await
}

pub async fn run_file_sync_loop(
    config_mgr: ConfigManager,
    db: Database,
    handle: TaskHandle,
) {
    info!("Starting Remote Sync & Folder Ingestion Watcher Engine");

    loop {
        let config = config_mgr.get().await;
        if config.file_sync.enabled {
            let mut total_synced = 0usize;

            // 1. Process custom Remote Sync / Resilio Ingestion Folder Mappings
            for mapping in &config.file_sync.mappings {
                if mapping.watch_dir.trim().is_empty() || mapping.post_dir.trim().is_empty() {
                    continue;
                }

                if let Ok(count) = sync_mapping_directory(
                    mapping,
                    &config.file_sync.sync_cmd,
                    &db,
                ).await {
                    total_synced += count;
                }
            }

            // 2. Backward compatibility: Process per-node legacy pre/post definitions if any
            for (node_name, node_cfg) in &config.nodes {
                if !node_cfg.enabled || node_cfg.fetcher_only {
                    continue;
                }

                if let (Some(pre), Some(post)) = (&node_cfg.tv_pre, &config.file_sync.tv_post) {
                    if let Ok(count) = sync_directory_files(pre, post, &config.file_sync.sync_cmd, "TV", node_name, &db).await {
                        total_synced += count;
                    }
                }

                if let (Some(pre), Some(post)) = (&node_cfg.movie_pre, &config.file_sync.movie_post) {
                    if let Ok(count) = sync_directory_files(pre, post, &config.file_sync.sync_cmd, "Movie", node_name, &db).await {
                        total_synced += count;
                    }
                }

                if let (Some(pre), Some(post)) = (&node_cfg.music_pre, &config.file_sync.music_post) {
                    if let Ok(count) = sync_directory_files(pre, post, &config.file_sync.sync_cmd, "Music", node_name, &db).await {
                        total_synced += count;
                    }
                }

                // 3. Queue Cleaner
                if let Some(days) = config.file_sync.clean_queue_days {
                    if days > 0 {
                        clean_staging_queues(node_cfg, days).await;
                    }
                }
            }

            // If files were synced, notify & trigger Plex library refresh
            if total_synced > 0 {
                info!("Completed remote sync ingestion batch: {} files transferred to Arr intake", total_synced);
                
                // Category filtering (and whether any target even wants "sync" events) is now
                // per-target inside dispatch itself — no legacy notify_on_sync pre-check needed.
                NotificationManager::dispatch(
                    &config.notifications,
                    "sync.completed",
                    None,
                    "Remote Sync Ingestion Complete",
                    &format!("Successfully ingested {} remote media files into *arr intake queues.", total_synced),
                    Some("#10B981"), // Green
                ).await;

                if config.plex.enabled && config.plex.refresh_on_sync {
                    for plex_node in &config.plex.nodes {
                        let token = plex_node.token_override.as_deref().unwrap_or(&config.plex.token);
                        let _ = refresh_plex_sections(&plex_node.url, token).await;
                    }
                }
            }
        }

        let interval = config.file_sync.interval_secs.max(10);
        heartbeat_sleep(&handle, Duration::from_secs(interval)).await;
    }
}

async fn sync_mapping_directory(
    mapping: &crate::config::RemoteSyncFolderMapping,
    default_cmd: &str,
    db: &Database,
) -> anyhow::Result<usize> {
    let watch_path = Path::new(&mapping.watch_dir);
    let post_path = Path::new(&mapping.post_dir);

    if !watch_path.exists() || !post_path.exists() {
        return Ok(0);
    }

    let mut count = 0usize;
    let now = std::time::SystemTime::now();

    for entry in walk_tree(watch_path, 4, false).await {
        if !entry.file_type().is_file() {
            continue;
        }

        let file_path = entry.path();
        let file_name = file_path.file_name().and_then(|f| f.to_str()).unwrap_or_default();

        // Skip temporary Resilio / Syncthing files, partial downloads, and dotfiles
        if file_name.starts_with('.')
            || file_name.ends_with(".bts")
            || file_name.ends_with(".sync")
            || file_name.ends_with(".part")
            || file_name.ends_with(".tmp")
            || file_name.starts_with("!sync")
            || file_path.to_string_lossy().contains(".sync")
        {
            continue;
        }

        // Check settle time (ensure remote sync finished writing)
        if let Ok(meta) = entry.metadata() {
            if let Ok(modified) = meta.modified() {
                if let Ok(elapsed) = now.duration_since(modified) {
                    if elapsed.as_secs() < mapping.settle_time_secs {
                        debug!("File '{}' still settling ({}s < {}s), skipping this cycle", file_name, elapsed.as_secs(), mapping.settle_time_secs);
                        continue;
                    }
                }
            }
        }

        // Relative path preservation
        if let Ok(rel_path) = file_path.strip_prefix(watch_path) {
            let target_dest = post_path.join(rel_path);
            if target_dest.exists() {
                continue; // Already exists at destination
            }

            if let Some(target_parent) = target_dest.parent() {
                let _ = tokio::fs::create_dir_all(target_parent).await;
            }

            info!("Ingesting remote sync file [{}] {} -> {}", mapping.name, file_path.display(), target_dest.display());

            let staging_dest = staging_path_for(&target_dest);
            let status = if mapping.delete_source_after_move {
                Command::new("mv")
                    .arg("--")
                    .arg(file_path)
                    .arg(&staging_dest)
                    .status()
                    .await
                    .map(|s| s.success())
            } else {
                run_sync_command(default_cmd, file_path, &staging_dest).await
            };

            match status {
                Ok(true) => {
                    if let Err(e) = finalize_staged_copy(&staging_dest, &target_dest).await {
                        error!("Ingested '{}' but failed to finalize into place at {}: {}", file_name, target_dest.display(), e);
                        continue;
                    }
                    count += 1;
                    let _ = db.log_event(
                        "remote_sync",
                        "info",
                        &format!("Ingested remote sync file '{}' -> '{}' for {}", file_name, target_dest.display(), mapping.name),
                        None,
                    );
                }
                Ok(false) => {
                    let _ = tokio::fs::remove_file(&staging_dest).await;
                    warn!("Ingestion command exited with non-zero status: {}", file_path.display());
                }
                Err(e) => {
                    let _ = tokio::fs::remove_file(&staging_dest).await;
                    error!("Failed to execute ingestion command for {}: {}", file_path.display(), e);
                }
            }
        }
    }

    if mapping.delete_source_after_move {
        cleanup_empty_dirs(watch_path).await;
    }

    Ok(count)
}

/// Walks a folder tree on a blocking thread (a big queue folder takes a while to list).
async fn walk_tree(root: &Path, max_depth: usize, contents_first: bool) -> Vec<walkdir::DirEntry> {
    let root = root.to_path_buf();
    tokio::task::spawn_blocking(move || {
        WalkDir::new(root)
            .min_depth(1)
            .max_depth(max_depth)
            .contents_first(contents_first)
            .into_iter()
            .filter_map(|e| e.ok())
            .collect()
    })
    .await
    .unwrap_or_default()
}

async fn cleanup_empty_dirs(root: &Path) {
    let dirs: Vec<PathBuf> = walk_tree(root, 5, true)
        .await
        .into_iter()
        .filter(|e| e.file_type().is_dir())
        .map(|e| e.into_path())
        .collect();

    for dir in dirs {
        let _ = tokio::fs::remove_dir(&dir).await;
    }
}

async fn sync_directory_files(
    source_dir: &str,
    dest_dir: &str,
    sync_cmd: &str,
    media_type: &str,
    node: &str,
    db: &Database,
) -> anyhow::Result<usize> {
    let source_path = Path::new(source_dir);
    let dest_path = Path::new(dest_dir);

    if !source_path.exists() || !dest_path.exists() {
        return Ok(0);
    }

    let mut count = 0usize;

    for entry in walk_tree(source_path, 4, false).await {
        if !entry.file_type().is_file() {
            continue;
        }

        let file_path = entry.path();
        let file_name = file_path.file_name().and_then(|f| f.to_str()).unwrap_or_default();

        // Skip partial downloads, torrent sync temp files, and hidden files
        if file_name.starts_with('.') || file_name.ends_with(".bts") || file_name.ends_with(".part") || file_path.to_string_lossy().contains(".sync") {
            continue;
        }

        // Relative path preservation
        if let Ok(rel_path) = file_path.strip_prefix(source_path) {
            let target_dest = dest_path.join(rel_path);
            if target_dest.exists() {
                continue; // Already exists at destination
            }

            if let Some(target_parent) = target_dest.parent() {
                let _ = tokio::fs::create_dir_all(target_parent).await;
            }

            debug!("Syncing [{}] {} -> {}", media_type, file_path.display(), target_dest.display());

            // Run sync command directly without invoking a shell, staging into a hidden
            // same-directory name so a killed transfer never leaves a partial file at
            // target_dest for the exists()-check above to mistake for "already synced".
            let staging_dest = staging_path_for(&target_dest);
            let status = run_sync_command(sync_cmd, file_path, &staging_dest).await;

            match status {
                Ok(true) => {
                    if let Err(e) = finalize_staged_copy(&staging_dest, &target_dest).await {
                        error!("Synced '{}' but failed to finalize into place at {}: {}", file_name, target_dest.display(), e);
                        continue;
                    }
                    count += 1;
                    let _ = db.log_event(
                        "file_sync",
                        "info",
                        &format!("Synced {} file '{}' from node {}", media_type, file_name, node),
                        None,
                    );
                }
                Ok(false) => {
                    let _ = tokio::fs::remove_file(&staging_dest).await;
                    warn!("Sync command exited with non-zero status: {}", file_path.display());
                }
                Err(e) => {
                    let _ = tokio::fs::remove_file(&staging_dest).await;
                    error!("Failed to execute sync command for {}: {}", file_path.display(), e);
                }
            }
        }
    }

    Ok(count)
}

async fn clean_staging_queues(node_cfg: &crate::config::FetcherNodeConfig, max_age_days: u64) {
    let pre_dirs = [&node_cfg.tv_pre, &node_cfg.movie_pre, &node_cfg.music_pre];
    for dir in pre_dirs.into_iter().flatten() {
        let dir = PathBuf::from(dir);
        let max_age = std::time::Duration::from_secs(max_age_days.saturating_mul(86_400));
        match tokio::task::spawn_blocking(move || prune_old_files(&dir, max_age)).await {
            Ok(Ok(n)) if n > 0 => info!("Staging cleanup removed {} old file(s)", n),
            Ok(Err(e)) => warn!("Staging cleanup skipped: {}", e),
            _ => {}
        }
    }
}

/// Directories that must never be cleaned, whatever the config says.
const PROTECTED_DIRS: &[&str] = &["/", "/bin", "/boot", "/dev", "/etc", "/home", "/lib", "/lib64", "/media", "/mnt", "/opt", "/proc", "/root", "/run", "/sbin", "/srv", "/sys", "/tmp", "/usr", "/var", "/data", "/store", "/Users", "/Volumes", "/System", "/Library"];

/// Deletes files older than `max_age` under `root`, then directories left empty. Hidden entries
/// (`.something`, such as sync tool state) are left alone, symlinks are removed as links and never
/// followed, and a directory is removed only when nothing newer is left inside it. The old
/// `find -mtime … -exec rm -rf` went by a directory's own age and could take newer files with it.
pub(crate) fn prune_old_files(root: &Path, max_age: std::time::Duration) -> std::io::Result<usize> {
    let canon = root.canonicalize()?;
    if canon.components().count() < 3 || PROTECTED_DIRS.iter().any(|p| canon == Path::new(p)) {
        return Err(std::io::Error::other(format!("refusing to clean {}", canon.display())));
    }
    let cutoff = std::time::SystemTime::now().checked_sub(max_age).unwrap_or(std::time::UNIX_EPOCH);
    let mut removed = 0usize;
    // Directories we emptied this run: removing their files bumped their mtime, so they'd
    // otherwise wait another full period.
    let mut emptied: std::collections::HashSet<PathBuf> = std::collections::HashSet::new();
    // Walk top-down so hidden folders are skipped whole (`filter_entry` with `contents_first`
    // skips the wrong directory: rejecting `.sync` after its contents dropped the rest of its
    // parent too, depending on directory order). Then go through the list backwards, so
    // files come before the folders holding them.
    let entries: Vec<walkdir::DirEntry> = WalkDir::new(&canon)
        .min_depth(1)
        .follow_links(false)
        .into_iter()
        .filter_entry(|e| !e.file_name().to_string_lossy().starts_with('.'))
        .flatten()
        .collect();
    for entry in entries.into_iter().rev() {
        let ft = entry.file_type();
        if ft.is_dir() {
            // Only empty directories go, and only if they're old too.
            let old = emptied.contains(entry.path())
                || entry.metadata().ok().and_then(|m| m.modified().ok()).is_some_and(|t| t < cutoff);
            if old && std::fs::remove_dir(entry.path()).is_ok() {
                removed += 1;
                if let Some(p) = entry.path().parent() {
                    emptied.insert(p.to_path_buf());
                }
            }
        } else {
            let old = entry.metadata().ok().and_then(|m| m.modified().ok()).is_some_and(|t| t < cutoff);
            if old && std::fs::remove_file(entry.path()).is_ok() {
                removed += 1;
                if let Some(p) = entry.path().parent() {
                    emptied.insert(p.to_path_buf());
                }
            }
        }
    }
    Ok(removed)
}

pub async fn refresh_plex_sections(plex_url: &str, token: &str) -> anyhow::Result<()> {
    let client = crate::net::pooled(Duration::from_secs(10));
    crate::api::validate_integration_url(plex_url).map_err(|e| anyhow::anyhow!("Plex URL: {e}"))?;
    // The token goes in a header, not the URL, so it stays out of access logs.
    let url = format!("{}/library/sections/all/refresh", plex_url.trim_end_matches('/'));
    let _ = client
        .get(&url)
        .header("X-Plex-Token", token)
        .send()
        .await
        .map_err(|e| anyhow::anyhow!(crate::net::error_text(&e)))?;
    info!("Triggered Plex library sections refresh at {}", plex_url);
    Ok(())
}

#[cfg(test)]
mod tests {
    #[test]
    fn common_existing_commands_still_pass() {
        // Commands real installs already use must keep saving after the stricter checks.
        for cmd in ["cp -al", "cp -av", "cp -a", "rsync -a"] {
            assert!(super::validate_sync_cmd(cmd).is_ok(), "sync: {cmd}");
        }
        for cmd in ["cp -al", "cp -alv", "cp -av", "cp -a", "ln", "rsync -a", "mv"] {
            assert!(super::validate_copy_command(cmd, &["cp", "ln", "rsync", "mv"]).is_ok(), "copy: {cmd}");
        }
    }

    use super::*;

    fn scratch(tag: &str) -> PathBuf {
        let p = std::env::temp_dir().join(format!("conduit-{tag}-{}", uuid::Uuid::new_v4().simple()));
        std::fs::create_dir_all(&p).unwrap();
        p
    }

    #[test]
    fn copy_commands_are_checked() {
        for ok in ["cp -al", "cp -av", "cp --reflink=auto -a", "rsync -avP --partial", "ln -s", "mv -f", "rclone copy --transfers=4", ""] {
            assert!(validate_sync_cmd(ok).is_ok(), "{ok}");
        }
        for bad in ["./bin/cp -a", "sh -c", "rsync -e x", "rsync --rsh=x", "rsync -ae", "rsync --rsync-path=x", "cp -a extra", "rclone --config=x copy", "rclone serve", "cp --target-directory=x", "cp -S"] {
            assert!(validate_sync_cmd(bad).is_err(), "{bad}");
        }
    }

    #[test]
    fn prune_keeps_new_files_and_hidden_entries() {
        let root = scratch("prune");
        let stage = root.join("stage");
        let old_dir = stage.join("Old.Show.S01");
        std::fs::create_dir_all(&old_dir).unwrap();
        std::fs::write(old_dir.join("old.mkv"), b"x").unwrap();
        std::fs::write(old_dir.join("new.mkv"), b"x").unwrap();
        std::fs::create_dir_all(stage.join(".sync")).unwrap();
        std::fs::write(stage.join(".sync").join("state"), b"x").unwrap();
        let long_ago = std::time::SystemTime::now() - Duration::from_secs(8 * 86_400);
        std::fs::File::options().write(true).open(old_dir.join("old.mkv")).unwrap().set_modified(long_ago).unwrap();
        std::fs::File::options().write(true).open(stage.join(".sync").join("state")).unwrap().set_modified(long_ago).unwrap();

        let week = Duration::from_secs(7 * 86_400);
        assert_eq!(prune_old_files(&stage, week).unwrap(), 1);
        assert!(!old_dir.join("old.mkv").exists());
        assert!(old_dir.join("new.mkv").exists(), "a newer file in an old folder must stay");
        assert!(stage.join(".sync").join("state").exists(), "hidden entries are left alone");
        std::fs::remove_dir_all(&root).unwrap();
    }

    #[cfg(unix)]
    #[tokio::test]
    async fn native_copy_skips_symlinks() {
        let root = scratch("link");
        let src = root.join("src");
        std::fs::create_dir_all(&src).unwrap();
        std::fs::write(src.join("a.mkv"), b"x").unwrap();
        std::fs::write(root.join("outside.txt"), b"x").unwrap();
        std::os::unix::fs::symlink(root.join("outside.txt"), src.join("linked.txt")).unwrap();
        sync_path_native(&src, &root.join("dst")).await.unwrap();
        assert!(root.join("dst").join("a.mkv").exists());
        assert!(!root.join("dst").join("linked.txt").exists());
        std::fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn test_is_native_hardlink_cmd() {
        assert!(is_native_hardlink_cmd(""));
        assert!(is_native_hardlink_cmd("cp -al"));
        assert!(is_native_hardlink_cmd("cp -al -v"));
        assert!(is_native_hardlink_cmd("cp -l"));
        assert!(!is_native_hardlink_cmd("cp -a"));
        assert!(!is_native_hardlink_cmd("rsync -av"));
        assert!(!is_native_hardlink_cmd("rclone copy"));
    }

    #[tokio::test]
    async fn test_sync_path_native_hardlink_file_and_dir() {
        let dir = tempfile::tempdir().unwrap();
        let src_file = dir.path().join("movie.mkv");
        std::fs::write(&src_file, b"video-data").unwrap();
        let dst_file = dir.path().join("staging").join("movie.mkv");
        sync_path_native(&src_file, &dst_file).await.unwrap();
        assert_eq!(std::fs::read(&dst_file).unwrap(), b"video-data");
        #[cfg(unix)]
        {
            use std::os::unix::fs::MetadataExt;
            assert_eq!(
                std::fs::metadata(&src_file).unwrap().ino(),
                std::fs::metadata(&dst_file).unwrap().ino()
            );
        }

        let src_dir = dir.path().join("Show.S01");
        std::fs::create_dir_all(src_dir.join("Extras")).unwrap();
        std::fs::write(src_dir.join("ep1.mkv"), b"ep1").unwrap();
        std::fs::write(src_dir.join("Extras").join("behind.mkv"), b"extra").unwrap();
        let dst_dir = dir.path().join("staging_dir").join("Show.S01");
        sync_path_native(&src_dir, &dst_dir).await.unwrap();
        assert_eq!(std::fs::read(dst_dir.join("ep1.mkv")).unwrap(), b"ep1");
        assert_eq!(std::fs::read(dst_dir.join("Extras").join("behind.mkv")).unwrap(), b"extra");
    }

    #[cfg(unix)]
    #[tokio::test]
    async fn a_symlinked_single_file_is_not_copied() {
        let dir = tempfile::tempdir().unwrap();
        let secret = dir.path().join("secret.txt");
        std::fs::write(&secret, "private").unwrap();
        let link = dir.path().join("Some.Movie.2024.mkv");
        std::os::unix::fs::symlink(&secret, &link).unwrap();
        let dest = dir.path().join("queue").join("Some.Movie.2024.mkv");
        assert!(sync_path_native(&link, &dest).await.is_err());
        assert!(dest.symlink_metadata().is_err(), "nothing may be written");
    }
}
