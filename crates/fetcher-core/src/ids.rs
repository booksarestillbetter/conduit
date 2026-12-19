//! Helpers shared by drivers whose backend has no numeric torrent id of its own.

/// A numeric torrent id that never changes for a given info hash.
///
/// Transmission gives each torrent a stable number; qBittorrent and Deluge only know torrents by
/// their info hash. Numbering them by list position (as the drivers used to) meant the numbers
/// moved whenever the list changed order or a torrent was removed, so an action taken on "torrent
/// 7" could land on a different torrent. Deriving the id from the hash keeps it stable across
/// reads, restarts and removals.
///
/// The id uses the first 52 bits of the hash, so it survives a round trip through JavaScript
/// numbers (the web UI) and is always positive. Hashes that aren't hex fall back to a stable
/// FNV-1a digest of the text.
pub fn id_from_hash(hash: &str) -> i64 {
    const MASK: u64 = (1 << 52) - 1;
    let hex: String = hash.trim().chars().take(13).collect();
    if hex.len() == 13 {
        if let Ok(v) = u64::from_str_radix(&hex, 16) {
            return (v & MASK) as i64;
        }
    }
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    for b in hash.trim().to_ascii_lowercase().bytes() {
        h ^= u64::from(b);
        h = h.wrapping_mul(0x0100_0000_01b3);
    }
    (h & MASK) as i64
}

/// A tracker's `host:port` from its announce URL, the way Transmission reports it
/// (`tracker.example.org:443`). Works for `http`, `https` and `udp` trackers; the port is left
/// out when the URL doesn't give one.
/// A host ready for `scheme://{host}:{port}`: IPv6 addresses get their brackets.
pub fn url_host(host: &str) -> String {
    let h = host.trim();
    if h.contains(':') && !h.starts_with('[') { format!("[{h}]") } else { h.to_string() }
}

pub fn tracker_host(announce: &str) -> String {
    let rest = announce.trim();
    let rest = rest.split_once("://").map(|(_, r)| r).unwrap_or(rest);
    let authority = rest.split(['/', '?', '#']).next().unwrap_or(rest);
    let authority = authority.rsplit_once('@').map(|(_, h)| h).unwrap_or(authority);
    authority.to_ascii_lowercase()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ids_are_stable_and_distinct() {
        let a = "aaf4c61ddcc5e8a2dabede0f3b482cd9aea9434d";
        let b = "0123456789abcdef0123456789abcdef01234567";
        assert_eq!(id_from_hash(a), id_from_hash(a));
        assert_eq!(id_from_hash(a), id_from_hash(&a.to_uppercase()));
        assert_ne!(id_from_hash(a), id_from_hash(b));
        assert!(id_from_hash(a) > 0 && id_from_hash(a) < (1 << 52));
        assert!(id_from_hash("not a hash") >= 0);
        assert_eq!(id_from_hash("not a hash"), id_from_hash("not a hash"));
    }

    #[test]
    fn tracker_hosts() {
        assert_eq!(tracker_host("https://tracker.example.org:443/announce?passkey=x"), "tracker.example.org:443");
        assert_eq!(tracker_host("udp://open.example.net:1337/announce"), "open.example.net:1337");
        assert_eq!(tracker_host("http://Tracker.Example.org/abc/announce"), "tracker.example.org");
        assert_eq!(tracker_host("tracker.example.org:80"), "tracker.example.org:80");
    }
}
