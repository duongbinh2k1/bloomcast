/// Safety limits applied while reading a package. Defaults follow
/// `docs/03-architecture.md` §Safety limits.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Limits {
    /// Maximum size of the package file itself.
    pub max_package_bytes: u64,
    /// Maximum sum of the uncompressed sizes of all entries.
    pub max_total_uncompressed_bytes: u64,
    /// Maximum uncompressed/compressed ratio of a single entry.
    pub max_compression_ratio: u64,
    /// Entries smaller than this are exempt from the ratio check
    /// (tiny, highly repetitive XML can legitimately compress very well).
    pub ratio_check_min_bytes: u64,
    /// Maximum number of zip entries.
    pub max_entries: usize,
}

const MIB: u64 = 1024 * 1024;

impl Default for Limits {
    fn default() -> Self {
        Self {
            max_package_bytes: 20 * MIB,
            max_total_uncompressed_bytes: 200 * MIB,
            max_compression_ratio: 100,
            ratio_check_min_bytes: MIB,
            max_entries: 2_000,
        }
    }
}
