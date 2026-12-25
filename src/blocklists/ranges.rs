//! Reading blocklists in the formats they come in, and merging them.

use std::net::{Ipv4Addr, Ipv6Addr};

#[derive(Debug, Clone, PartialEq)]
pub enum Entry {
    V4(u32, u32),
    V6(u128, u128),
    Host(String),
}

#[derive(Debug, Clone, PartialEq)]
pub enum Line {
    /// Empty, a comment, or an entry its own list says is allowed.
    Skip,
    Bad,
    Entry(Entry, String),
}

/// Also takes zero-padded octets (`001.002.003.004`), which older lists are full of.
fn v4(s: &str) -> Option<u32> {
    let mut parts = s.split('.');
    let mut n = 0u32;
    for _ in 0..4 {
        let p = parts.next()?;
        if p.is_empty() || p.len() > 3 || !p.bytes().all(|b| b.is_ascii_digit()) {
            return None;
        }
        n = n << 8 | p.parse::<u8>().ok()? as u32;
    }
    parts.next().is_none().then_some(n)
}

/// One address as a range of one.
pub fn address(s: &str) -> Option<Entry> {
    let s = s.trim();
    if let Some(a) = v4(s) {
        return Some(Entry::V4(a, a));
    }
    let a: Ipv6Addr = s.parse().ok()?;
    Some(match a.to_ipv4_mapped() {
        Some(m) => Entry::V4(m.into(), m.into()),
        None => Entry::V6(a.into(), a.into()),
    })
}

/// `a-b`, `a/prefix` or a single address.
pub fn range(s: &str) -> Option<Entry> {
    let s = s.trim();
    if let Some((a, b)) = s.split_once('-') {
        return match (address(a)?, address(b)?) {
            (Entry::V4(a, _), Entry::V4(b, _)) => Some(Entry::V4(a.min(b), a.max(b))),
            (Entry::V6(a, _), Entry::V6(b, _)) => Some(Entry::V6(a.min(b), a.max(b))),
            _ => None,
        };
    }
    let Some((a, bits)) = s.split_once('/') else { return address(s) };
    let bits: u32 = bits.trim().parse().ok()?;
    match address(a)? {
        Entry::V4(a, _) if bits <= 32 => {
            let host = u32::MAX.checked_shr(bits).unwrap_or(0);
            Some(Entry::V4(a & !host, a | host))
        }
        Entry::V6(a, _) if bits <= 128 => {
            let host = u128::MAX.checked_shr(bits).unwrap_or(0);
            Some(Entry::V6(a & !host, a | host))
        }
        _ => None,
    }
}

pub fn host(s: &str) -> Option<String> {
    let s = s.trim().trim_end_matches('.').to_ascii_lowercase();
    let ok = s.len() <= 253
        && s.contains('.')
        && s.split('.').all(|l| !l.is_empty() && l.len() <= 63 && l.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_'))
        && s.rsplit('.').next().is_some_and(|tld| tld.starts_with(|c: char| c.is_ascii_alphabetic()));
    ok.then_some(s)
}

/// A line that would block a quarter of the internet or more is a mistake, or a joke.
fn sane(e: &Entry) -> bool {
    match e {
        Entry::V4(a, b) => b - a <= 1 << 30,
        Entry::V6(a, b) => !(*a <= 0x2000 << 112 && *b >= (0x4000 << 112) - 1),
        Entry::Host(_) => true,
    }
}

/// PeerGuardian (`name:a-b`), eMule (`a - b , level , name`), CIDR, single addresses, hosts files
/// (`0.0.0.0 name`), plain host names and `||name^`.
pub fn parse_line(raw: &str) -> Line {
    let t = raw.trim().trim_start_matches('\u{feff}');
    if t.is_empty() || t.starts_with(['#', ';', '!', '[']) || t.starts_with("//") {
        return Line::Skip;
    }
    let entry = |e: Entry, label: &str| {
        if sane(&e) { Line::Entry(e, label.split_whitespace().collect::<Vec<_>>().join(" ")) } else { Line::Bad }
    };
    if let Some(e) = range(t) {
        return entry(e, "");
    }
    if let Some((label, r)) = t.rsplit_once(':') {
        if let Some(e @ Entry::V4(..)) = range(r) {
            return entry(e, label);
        }
    }
    if let Some((label, r)) = t.split_once(':') {
        if let Some(e @ Entry::V6(..)) = r.contains('-').then(|| range(r)).flatten() {
            return entry(e, label);
        }
    }
    let mut fields = t.split(',').map(|f| f.trim().trim_matches('"'));
    if let Some(e) = fields.next().filter(|_| t.contains(',')).and_then(range) {
        let second = fields.next().unwrap_or("");
        return match second.parse::<u16>() {
            Ok(level) if level > 127 => Line::Skip,
            Ok(_) => entry(e, fields.next().unwrap_or("")),
            Err(_) => entry(e, second),
        };
    }
    if let Some(h) = t.strip_prefix("||").and_then(|r| r.split(['^', '/', '$']).next()).and_then(host) {
        return Line::Entry(Entry::Host(h.clone()), h);
    }
    let (token, rest) = t.split_once(|c: char| c.is_whitespace() || c == ';' || c == '#' || c == ',').unwrap_or((t, ""));
    let rest = rest.trim_matches(|c: char| c.is_whitespace() || c == ';' || c == '#');
    if let Some(b) = rest.strip_prefix('-') {
        let b = b.trim_start();
        let (b, label) = b.split_once(char::is_whitespace).unwrap_or((b, ""));
        if let Some(e) = range(&format!("{token}-{b}")) {
            return entry(e, label);
        }
    }
    if let Some(e) = range(token) {
        // A hosts file sends the names it blocks nowhere, or to the machine itself.
        if matches!(e, Entry::V4(0, 0) | Entry::V4(0x7f00_0001, 0x7f00_0001) | Entry::V6(0 | 1, 0 | 1)) && !rest.is_empty() {
            return match rest.split_whitespace().next().and_then(host) {
                Some(h) => Line::Entry(Entry::Host(h.clone()), h),
                None => Line::Skip,
            };
        }
        return entry(e, rest);
    }
    match host(token) {
        Some(h) => Line::Entry(Entry::Host(h.clone()), h),
        None => Line::Bad,
    }
}

/// The parts of `u32` and `u128` merging needs.
pub trait Addr: Copy + Ord {
    const MAX: Self;
    fn next(self) -> Self;
    fn prev(self) -> Self;
}
impl Addr for u32 {
    const MAX: Self = u32::MAX;
    fn next(self) -> Self { self + 1 }
    fn prev(self) -> Self { self - 1 }
}
impl Addr for u128 {
    const MAX: Self = u128::MAX;
    fn next(self) -> Self { self + 1 }
    fn prev(self) -> Self { self - 1 }
}

/// Sorts, and joins ranges that overlap or touch.
pub fn merge<T: Addr>(mut r: Vec<(T, T)>) -> Vec<(T, T)> {
    r.sort_unstable();
    let mut out: Vec<(T, T)> = Vec::with_capacity(r.len());
    for (a, b) in r {
        match out.last_mut() {
            Some(l) if l.1 == T::MAX || a <= l.1.next() => l.1 = l.1.max(b),
            _ => out.push((a, b)),
        }
    }
    out.shrink_to_fit();
    out
}

/// `from` without anything in `take`; both merged already.
pub fn subtract<T: Addr>(from: &[(T, T)], take: &[(T, T)]) -> Vec<(T, T)> {
    let mut out = Vec::with_capacity(from.len());
    let mut i = 0;
    for &(mut a, b) in from {
        while i < take.len() && take[i].1 < a {
            i += 1;
        }
        let mut j = i;
        let mut gone = false;
        while j < take.len() && take[j].0 <= b {
            let (x, y) = take[j];
            if x > a {
                out.push((a, x.prev()));
            }
            if y >= b {
                gone = true;
                break;
            }
            a = y.next();
            j += 1;
        }
        if !gone {
            out.push((a, b));
        }
    }
    out
}

pub fn contains<T: Addr>(merged: &[(T, T)], a: T) -> bool {
    let i = merged.partition_point(|r| r.0 <= a);
    i > 0 && a <= merged[i - 1].1
}

pub fn show(e: &Entry) -> String {
    match e {
        Entry::V4(a, b) => format!("{}-{}", Ipv4Addr::from(*a), Ipv4Addr::from(*b)),
        Entry::V6(a, b) => format!("{}-{}", Ipv6Addr::from(*a), Ipv6Addr::from(*b)),
        Entry::Host(h) => h.clone(),
    }
}

/// IPv4 and IPv6 ranges, first to last address.
pub type Ranges = (Vec<(u32, u32)>, Vec<(u128, u128)>);

/// Home networks, Tailscale and the machine itself: never blocked, whatever a list says, so
/// fetchers at home can still trade with each other.
pub fn home() -> Ranges {
    let mut out = (Vec::new(), Vec::new());
    for r in ["10.0.0.0/8", "100.64.0.0/10", "127.0.0.0/8", "169.254.0.0/16", "172.16.0.0/12", "192.168.0.0/16", "::1", "fc00::/7", "fe80::/10"] {
        match range(r) {
            Some(Entry::V4(a, b)) => out.0.push((a, b)),
            Some(Entry::V6(a, b)) => out.1.push((a, b)),
            _ => {}
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_common_format_is_read() {
        let ok = |s: &str, want: &str, label: &str| match parse_line(s) {
            Line::Entry(e, l) => assert_eq!((show(&e).as_str(), l.as_str()), (want, label), "{s}"),
            other => panic!("{s}: {other:?}"),
        };
        ok("Bad Dogs, Inc: East-Side:1.2.3.0-1.2.3.255", "1.2.3.0-1.2.3.255", "Bad Dogs, Inc: East-Side");
        ok("Kennel:2001:db8::-2001:db8::ff", "2001:db8::-2001:db8::ff", "Kennel");
        ok("001.002.003.000 - 001.002.003.255 , 000 , Some name", "1.2.3.0-1.2.3.255", "Some name");
        ok("1.2.3.4 - 1.2.3.9 , Some name", "1.2.3.4-1.2.3.9", "Some name");
        ok("1.10.16.0/20 ; SBL256894", "1.10.16.0-1.10.31.255", "SBL256894");
        ok("2001:db8::/32", "2001:db8::-2001:db8:ffff:ffff:ffff:ffff:ffff:ffff", "");
        ok("1.2.3.4", "1.2.3.4-1.2.3.4", "");
        ok("1.2.3.4\t10 # seen often", "1.2.3.4-1.2.3.4", "10 # seen often");
        ok("1.2.3.4 - 1.2.3.9 some label", "1.2.3.4-1.2.3.9", "some label");
        ok("9.9.9.9-9.9.9.1", "9.9.9.1-9.9.9.9", "");
        ok("::ffff:1.2.3.4", "1.2.3.4-1.2.3.4", "");
        ok("0.0.0.0 Tracker.Example.com # x", "tracker.example.com", "tracker.example.com");
        ok("127.0.0.1\tads.example.net", "ads.example.net", "ads.example.net");
        ok("||spy.example.org^$third-party", "spy.example.org", "spy.example.org");
        ok("peer.example.org", "peer.example.org", "peer.example.org");
        for s in ["", "# 1.2.3.4", "// x", "127.0.0.1 localhost", "1.2.3.4 - 1.2.3.9 , 200 , allowed"] {
            assert_eq!(parse_line(s), Line::Skip, "{s}");
        }
        for s in ["<html>", "0.0.0.0/0", "::/0", "1.2.3.999", "nonsense", "1.2.3.4/33", "You have exceeded your quota."] {
            assert_eq!(parse_line(s), Line::Bad, "{s}");
        }
    }

    #[test]
    fn ranges_merge_and_subtract() {
        assert_eq!(merge(vec![(10u32, 20), (1, 3), (4, 5), (15, 30), (u32::MAX, u32::MAX), (40, u32::MAX)]), vec![(1, 5), (10, 30), (40, u32::MAX)]);
        assert_eq!(subtract(&[(1u32, 10), (20, 30), (40, 50)], &[(0, 2), (5, 6), (9, 22), (30, 45)]), vec![(3, 4), (7, 8), (23, 29), (46, 50)]);
        // One allowed stretch can cover several blocked ones, and one blocked several allowed.
        assert_eq!(subtract(&[(1u32, 2), (4, 5), (7, 9)], &[(0, 8)]), vec![(9, 9)]);
        assert_eq!(subtract(&[(0u32, u32::MAX)], &[(0, 0), (u32::MAX, u32::MAX)]), vec![(1, u32::MAX - 1)]);
        let m = [(5u32, 6), (9, 9)];
        assert_eq!([4, 5, 6, 7, 9, 10].map(|a| contains(&m, a)), [false, true, true, false, true, false]);
    }
}
