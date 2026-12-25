/// A combined blocklist Conduit hosts, handed to a fetcher in whichever way it can take one.
#[derive(Debug, Clone, Default)]
pub struct HostedBlocklist {
    /// Off: undo what was applied earlier.
    pub enabled: bool,
    /// The list in PeerGuardian text format, for daemons that download it themselves.
    pub url: String,
    /// The same without IPv6, for daemons that can't read it.
    pub url_v4: String,
    /// Sorted ranges (first and last address) that don't overlap, for daemons that get them pushed.
    pub v4: Vec<(u32, u32)>,
    pub v6: Vec<(u128, u128)>,
    /// What this fetcher was given last time, to tell it apart from what a person added there.
    pub previous_v4: Vec<(u32, u32)>,
    pub previous_v6: Vec<(u128, u128)>,
}
