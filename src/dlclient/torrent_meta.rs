//! Just enough bencode to get a torrent's infohash, name and size, which is all the download
//! client needs (the fetcher reads the rest itself).

use sha1::{Digest, Sha1};

#[derive(Debug, Clone, PartialEq)]
pub struct TorrentMeta {
    /// v1 infohash (SHA-1 of the bencoded `info` dictionary), lowercase hex. The Arr apps use the
    /// same value as the download id.
    pub info_hash: String,
    pub name: String,
    pub total_size: i64,
    pub multi_file: bool,
}

/// Where the value starting at `pos` ends (exclusive).
fn value_end(b: &[u8], pos: usize, depth: usize) -> Result<usize, String> {
    if depth > 64 {
        return Err("bencode nested too deeply".into());
    }
    match b.get(pos) {
        Some(b'i') => {
            let end = b[pos..].iter().position(|&c| c == b'e').ok_or("unterminated integer")?;
            Ok(pos + end + 1)
        }
        Some(b'l') | Some(b'd') => {
            let mut p = pos + 1;
            loop {
                match b.get(p) {
                    Some(b'e') => return Ok(p + 1),
                    Some(_) => p = value_end(b, p, depth + 1)?,
                    None => return Err("unterminated list or dictionary".into()),
                }
            }
        }
        Some(c) if c.is_ascii_digit() => {
            let (start, len) = string_at(b, pos)?;
            Ok(start + len)
        }
        _ => Err("not bencode".into()),
    }
}

/// A byte string at `pos`: (where its bytes start, its length).
fn string_at(b: &[u8], pos: usize) -> Result<(usize, usize), String> {
    let colon = b[pos..].iter().position(|&c| c == b':').ok_or("bad string")? + pos;
    let len: usize = std::str::from_utf8(&b[pos..colon]).map_err(|_| "bad string length")?.parse().map_err(|_| "bad string length")?;
    let start = colon + 1;
    if start + len > b.len() {
        return Err("string runs past the end".into());
    }
    Ok((start, len))
}

fn int_at(b: &[u8], pos: usize) -> Option<i64> {
    if b.get(pos) != Some(&b'i') {
        return None;
    }
    let end = b[pos..].iter().position(|&c| c == b'e')? + pos;
    std::str::from_utf8(&b[pos + 1..end]).ok()?.parse().ok()
}

/// A dictionary entry: its key, and where its value starts and ends.
type Entry<'a> = (&'a [u8], usize, usize);

/// The entries of the dictionary at `pos`.
fn dict_entries(b: &[u8], pos: usize) -> Result<Vec<Entry<'_>>, String> {
    if b.get(pos) != Some(&b'd') {
        return Err("expected a dictionary".into());
    }
    let mut out = Vec::new();
    let mut p = pos + 1;
    while b.get(p) != Some(&b'e') {
        if p >= b.len() {
            return Err("unterminated dictionary".into());
        }
        let (ks, kl) = string_at(b, p)?;
        let v = ks + kl;
        let ve = value_end(b, v, 1)?;
        out.push((&b[ks..ks + kl], v, ve));
        p = ve;
    }
    Ok(out)
}

pub fn parse_torrent(bytes: &[u8]) -> Result<TorrentMeta, String> {
    let top = dict_entries(bytes, 0)?;
    let (_, is, ie) = top.iter().find(|(k, _, _)| *k == b"info").copied().ok_or("the torrent has no info dictionary")?;
    let info_hash = hex(&Sha1::digest(&bytes[is..ie]));
    let info = dict_entries(bytes, is)?;
    let mut name = String::new();
    let mut total: i64 = 0;
    let mut multi = false;
    for (k, vs, ve) in &info {
        match *k {
            b"name" | b"name.utf-8" if name.is_empty() || *k == b"name.utf-8" => {
                if let Ok((s, l)) = string_at(bytes, *vs) {
                    name = String::from_utf8_lossy(&bytes[s..s + l]).into_owned();
                }
            }
            b"length" => total = int_at(bytes, *vs).unwrap_or(0),
            b"files" => {
                multi = true;
                // A list of dictionaries, each with a `length`.
                let mut p = vs + 1;
                while p < *ve && bytes.get(p) != Some(&b'e') {
                    let end = value_end(bytes, p, 2)?;
                    if let Ok(file) = dict_entries(bytes, p) {
                        if let Some((_, ls, _)) = file.iter().find(|(k, _, _)| *k == b"length") {
                            total += int_at(bytes, *ls).unwrap_or(0);
                        }
                    }
                    p = end;
                }
            }
            _ => {}
        }
    }
    if name.is_empty() {
        name = info_hash.clone();
    }
    Ok(TorrentMeta { info_hash, name, total_size: total, multi_file: multi })
}

/// The infohash (lowercase hex) and display name of a magnet link.
pub fn parse_magnet(uri: &str) -> Option<(String, Option<String>)> {
    let query = uri.strip_prefix("magnet:?")?;
    let mut hash = None;
    let mut name = None;
    for pair in query.split('&') {
        let (k, v) = pair.split_once('=').unwrap_or((pair, ""));
        let v = urlencoding::decode(&v.replace('+', " ")).map(|s| s.into_owned()).unwrap_or_else(|_| v.to_string());
        match k {
            "xt" if hash.is_none() => {
                if let Some(h) = v.strip_prefix("urn:btih:") {
                    hash = match h.len() {
                        40 if h.chars().all(|c| c.is_ascii_hexdigit()) => Some(h.to_ascii_lowercase()),
                        32 => base32_decode(h).filter(|b| b.len() == 20).map(|b| hex(&b)),
                        _ => None,
                    };
                }
            }
            "dn" => name = Some(v),
            _ => {}
        }
    }
    hash.map(|h| (h, name))
}

fn hex(b: &[u8]) -> String {
    b.iter().map(|x| format!("{x:02x}")).collect()
}

fn base32_decode(s: &str) -> Option<Vec<u8>> {
    let mut bits: u64 = 0;
    let mut n = 0;
    let mut out = Vec::new();
    for c in s.chars() {
        let v = match c.to_ascii_uppercase() {
            c @ 'A'..='Z' => c as u64 - 'A' as u64,
            c @ '2'..='7' => c as u64 - '2' as u64 + 26,
            '=' => break,
            _ => return None,
        };
        bits = (bits << 5) | v;
        n += 5;
        if n >= 8 {
            n -= 8;
            out.push((bits >> n) as u8);
            bits &= (1 << n) - 1;
        }
    }
    Some(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn single_file() -> Vec<u8> {
        b"d8:announce14:http://t/a/ann4:infod6:lengthi1234e4:name9:movie.mkv12:piece lengthi16384e6:pieces20:aaaaaaaaaaaaaaaaaaaaee".to_vec()
    }

    #[test]
    fn single_file_torrent() {
        let t = single_file();
        let m = parse_torrent(&t).unwrap();
        assert_eq!(m.name, "movie.mkv");
        assert_eq!(m.total_size, 1234);
        assert!(!m.multi_file);
        // SHA-1 of exactly the info dictionary's bytes.
        let start = t.windows(6).position(|w| w == b"4:info").unwrap() + 6;
        let info = &t[start..t.len() - 1];
        assert_eq!(m.info_hash, hex(&Sha1::digest(info)));
    }

    #[test]
    fn multi_file_torrent_adds_up_sizes() {
        let t = b"d4:infod5:filesld6:lengthi10e4:pathl5:a.mkveed6:lengthi5e4:pathl5:b.nfoeee4:name6:Folder12:piece lengthi1e6:pieces0:ee";
        let m = parse_torrent(t).unwrap();
        assert_eq!((m.name.as_str(), m.total_size, m.multi_file), ("Folder", 15, true));
    }

    #[test]
    fn garbage_is_refused() {
        assert!(parse_torrent(b"not a torrent").is_err());
        assert!(parse_torrent(b"d4:infod4:name").is_err());
        assert!(parse_torrent(b"de").is_err());
    }

    #[test]
    fn magnets_in_hex_and_base32() {
        let (h, n) = parse_magnet("magnet:?xt=urn:btih:C12FE1C06BBA254A9DC9F519B335AA7C1367A88A&dn=Some+Movie").unwrap();
        assert_eq!(h, "c12fe1c06bba254a9dc9f519b335aa7c1367a88a");
        assert_eq!(n.as_deref(), Some("Some Movie"));
        let (h32, _) = parse_magnet("magnet:?xt=urn:btih:YEX6DQDLXISUVHOJ6UM3GNNKPQJWPKEK").unwrap();
        assert_eq!(h32, "c12fe1c06bba254a9dc9f519b335aa7c1367a88a");
        assert!(parse_magnet("http://example.com/x.torrent").is_none());
    }
}
