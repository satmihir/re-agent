use std::collections::BTreeMap;

#[derive(Default)]
pub(crate) struct Checkpoints {
    streams: BTreeMap<String, BTreeMap<String, u64>>,
}

impl Checkpoints {
    pub fn set(&mut self, stream: &str, consumer: &str, sequence: u64) {
        let current = self.streams.entry(stream.to_owned()).or_default()
            .entry(consumer.to_owned()).or_default();
        assert!(sequence >= *current, "checkpoint cannot move backwards");
        *current = sequence;
    }

    pub fn remove(&mut self, stream: &str, consumer: &str) {
        if let Some(consumers) = self.streams.get_mut(stream) {
            consumers.remove(consumer);
        }
    }

    /// The completed position used to limit removal; None means no hold.
    pub fn completed_through(&self, stream: &str) -> Option<u64> {
        self.streams.get(stream).and_then(|consumers| consumers.values().copied().max())
    }
}
