// src/ip_asn.rs
//
// Opt-in peer IP enrichment (country + AS description) backed by iptoasn.com's free,
// license-free "ip2asn-combined" database — chosen instead of MaxMind GeoLite2, which requires
// a license/account. Format: tab-separated `range_start range_end AS_number country_code
// AS_description`, one row per allocated range (IPv4 and IPv6 combined in one file).
//
// The whole database (~717K rows) is parsed once into two sorted-by-range-start in-memory
// vectors (IPv4/IPv6 kept separate to avoid needing a shared 128-bit address space with
// collision handling) and looked up via binary search — cheap enough to run per-peer on every
// torrent-detail request rather than needing its own cache layer on top.
use serde::Serialize;
use std::io::Read as _;
use std::net::IpAddr;
use std::sync::Arc;

use parking_lot::RwLock;
use utoipa::ToSchema;

#[derive(Debug, Clone, Serialize, ToSchema)]
pub struct AsnInfo {
    pub country_code: String,
    pub asn: u32,
    pub as_name: String,
}

/// One address range. AS names and countries are shared through `AsnDb::names` and
/// `AsnDb::countries` (each stored once, not once per range: ~700k ranges share ~84k names and
/// ~250 country values).
#[derive(Debug, Clone, Copy)]
struct Range<T> {
    start: T,
    end: T,
    asn: u32,
    name: u32,
    country: u16,
}

#[derive(Debug, Default)]
pub struct AsnDb {
    v4: Vec<Range<u32>>,
    v6: Vec<Range<u128>>,
    names: Vec<Box<str>>,
    countries: Vec<Box<str>>,
}

/// Index of `value` in `table`, adding it the first time it's seen.
fn intern(table: &mut Vec<Box<str>>, ids: &mut std::collections::HashMap<Box<str>, u32>, value: &str) -> u32 {
    if let Some(&id) = ids.get(value) {
        return id;
    }
    let id = table.len() as u32;
    table.push(value.into());
    ids.insert(value.into(), id);
    id
}

impl AsnDb {
    pub fn len(&self) -> usize {
        self.v4.len() + self.v6.len()
    }

    pub fn is_empty(&self) -> bool {
        self.v4.is_empty() && self.v6.is_empty()
    }

    fn info<T>(&self, r: &Range<T>) -> AsnInfo {
        AsnInfo {
            country_code: self.countries.get(r.country as usize).map(|c| c.to_string()).unwrap_or_default(),
            asn: r.asn,
            as_name: self.names.get(r.name as usize).map(|n| n.to_string()).unwrap_or_default(),
        }
    }

    pub fn lookup(&self, ip: IpAddr) -> Option<AsnInfo> {
        // Peers often show up as "::ffff:1.2.3.4"; those are IPv4 addresses.
        let ip = match ip {
            IpAddr::V6(v6) => v6.to_ipv4_mapped().map(IpAddr::V4).unwrap_or(ip),
            v4 => v4,
        };
        // Ranges are sorted by start. The nearest one may end early when a smaller range sits
        // inside a bigger one, so look back a few entries for one that covers the address.
        const LOOK_BACK: usize = 8;
        match ip {
            IpAddr::V4(v4) => {
                let target = u32::from(v4);
                let idx = self.v4.partition_point(|r| r.start <= target);
                let r = self.v4[idx.saturating_sub(LOOK_BACK)..idx].iter().rev().find(|r| target <= r.end)?;
                Some(self.info(r))
            }
            IpAddr::V6(v6) => {
                let target = u128::from(v6);
                let idx = self.v6.partition_point(|r| r.start <= target);
                let r = self.v6[idx.saturating_sub(LOOK_BACK)..idx].iter().rev().find(|r| target <= r.end)?;
                Some(self.info(r))
            }
        }
    }
}

/// Parses a gzip-compressed `ip2asn-combined.tsv.gz` payload. Rows with `asn == 0` are
/// iptoasn.com's "Not routed" / unallocated entries — skipped, since there's nothing useful to
/// report for them (never real torrent peers in practice). Read line by line, so the ~60 MB of
/// text is never held in memory at once.
pub fn parse_tsv_gz(bytes: &[u8]) -> anyhow::Result<AsnDb> {
    use std::io::BufRead;
    // The real file is ~60 MB unpacked; cap it so a bad download can't run forever.
    const MAX_UNPACKED: u64 = 512 * 1024 * 1024;
    let decoder = flate2::read::GzDecoder::new(bytes);
    let mut reader = std::io::BufReader::new(decoder.take(MAX_UNPACKED + 1));

    let mut db = AsnDb::default();
    let mut name_ids: std::collections::HashMap<Box<str>, u32> = std::collections::HashMap::new();
    let mut country_ids: std::collections::HashMap<Box<str>, u32> = std::collections::HashMap::new();
    let mut line = String::new();
    let mut total: u64 = 0;

    loop {
        line.clear();
        let n = reader.read_line(&mut line)?;
        if n == 0 {
            break;
        }
        total += n as u64;
        if total > MAX_UNPACKED {
            anyhow::bail!("ASN database is larger than expected; refusing it");
        }
        let mut parts = line.trim_end_matches(['\n', '\r']).split('\t');
        let (Some(start_s), Some(end_s), Some(asn_s), Some(country), Some(name)) =
            (parts.next(), parts.next(), parts.next(), parts.next(), parts.next())
        else {
            continue;
        };

        let Ok(asn) = asn_s.parse::<u32>() else { continue };
        if asn == 0 {
            continue;
        }
        let (Ok(start_ip), Ok(end_ip)) = (start_s.parse::<IpAddr>(), end_s.parse::<IpAddr>()) else {
            continue;
        };
        let name = intern(&mut db.names, &mut name_ids, name);
        let Ok(country) = u16::try_from(intern(&mut db.countries, &mut country_ids, country)) else { continue };

        match (start_ip, end_ip) {
            (IpAddr::V4(s), IpAddr::V4(e)) => db.v4.push(Range { start: u32::from(s), end: u32::from(e), asn, name, country }),
            (IpAddr::V6(s), IpAddr::V6(e)) => db.v6.push(Range { start: u128::from(s), end: u128::from(e), asn, name, country }),
            _ => {}
        }
    }

    db.v4.sort_by_key(|r| r.start);
    db.v6.sort_by_key(|r| r.start);
    db.v4.shrink_to_fit();
    db.v6.shrink_to_fit();
    db.names.shrink_to_fit();
    db.countries.shrink_to_fit();
    Ok(db)
}

/// Shared, hot-swappable database read by peer-list enrichment and written by
/// `engines::ip_asn_updater`. `None` while disabled or before the first successful load.
pub type IpAsnCache = Arc<RwLock<Option<AsnDb>>>;

pub fn new_cache() -> IpAsnCache {
    Arc::new(RwLock::new(None))
}

pub fn lookup(cache: &IpAsnCache, ip_str: &str) -> Option<AsnInfo> {
    let ip: IpAddr = ip_str.parse().ok()?;
    cache.read().as_ref()?.lookup(ip)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn gz(text: &str) -> Vec<u8> {
        use std::io::Write;
        let mut e = flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::fast());
        e.write_all(text.as_bytes()).unwrap();
        e.finish().unwrap()
    }

    #[test]
    fn looks_up_ranges_with_shared_names() {
        let db = parse_tsv_gz(&gz("1.0.0.0\t1.0.0.255\t13335\tUS\tCLOUDFLARENET\n\
1.0.1.0\t1.0.3.255\t0\tNone\tNot routed\n\
1.0.4.0\t1.0.7.255\t13335\tUS\tCLOUDFLARENET\n\
2001:db8::\t2001:db8::ffff\t64500\tUnknown\tEXAMPLE-V6\r\n")).unwrap();
        assert_eq!(db.len(), 3);
        assert_eq!(db.names.len(), 2);
        let a = db.lookup("1.0.5.9".parse().unwrap()).unwrap();
        assert_eq!((a.country_code.as_str(), a.asn, a.as_name.as_str()), ("US", 13335, "CLOUDFLARENET"));
        assert!(db.lookup("1.0.2.1".parse().unwrap()).is_none());
        let v6 = db.lookup("2001:db8::10".parse().unwrap()).unwrap();
        assert_eq!((v6.country_code.as_str(), v6.as_name.as_str()), ("Unknown", "EXAMPLE-V6"));
        assert_eq!(db.lookup("::ffff:1.0.0.7".parse().unwrap()).unwrap().asn, 13335);
    }

    /// Compares against the real database when it's present (`CONDUIT_ASN_TSV=path/to/ip2asn-combined.tsv`).
    #[test]
    fn matches_a_plain_parse_of_the_real_file() {
        let Ok(path) = std::env::var("CONDUIT_ASN_TSV") else { return };
        let text = std::fs::read_to_string(path).unwrap();
        let db = parse_tsv_gz(&gz(&text)).unwrap();
        let mut checked = 0;
        for (i, line) in text.lines().enumerate().filter(|(i, _)| i % 97 == 0) {
            let f: Vec<&str> = line.split('\t').collect();
            if f.len() < 5 || f[2] == "0" {
                continue;
            }
            let ip: IpAddr = f[0].parse().unwrap();
            let got = db.lookup(ip).unwrap_or_else(|| panic!("line {i}: {ip} not found"));
            // A nested range may legitimately answer for the start of a bigger one.
            if got.asn.to_string() == f[2] {
                assert_eq!((got.country_code.as_str(), got.as_name.as_str()), (f[3], f[4]), "line {i}");
            }
            checked += 1;
        }
        assert!(checked > 1000);
    }
}
