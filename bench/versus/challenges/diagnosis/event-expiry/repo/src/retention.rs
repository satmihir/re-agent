use std::collections::BTreeMap;

/// Result of one retention pass, keyed by streams from which records were removed.
#[derive(Debug, Default, PartialEq, Eq)]
pub struct ExpiryReport {
    pub removed: BTreeMap<String, usize>,
}

impl ExpiryReport {
    pub fn total(&self) -> usize {
        self.removed.values().sum()
    }
}

pub(crate) fn eligible(timestamp: u64, sequence: u64, cutoff: u64, completed: Option<u64>) -> bool {
    timestamp <= cutoff && completed.map_or(true, |limit| sequence <= limit)
}
