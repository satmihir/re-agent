use crate::{checkpoint::Checkpoints, retention::{eligible, ExpiryReport}, store::Store, Event};

/// Coordinates the event store and consumer progress for all streams.
#[derive(Default)]
pub struct Journal {
    store: Store,
    checkpoints: Checkpoints,
}

impl Journal {
    pub fn new() -> Self { Self::default() }

    pub fn append(&mut self, stream: &str, event: Event) {
        self.store.append(stream, event);
    }

    /// Register a consumer or advance its last completed sequence.
    pub fn checkpoint(&mut self, stream: &str, consumer: &str, sequence: u64) {
        self.checkpoints.set(stream, consumer, sequence);
    }

    pub fn remove_consumer(&mut self, stream: &str, consumer: &str) {
        self.checkpoints.remove(stream, consumer);
    }

    pub fn read_after(&self, stream: &str, sequence: u64, limit: usize) -> Vec<Event> {
        self.store.read_after(stream, sequence, limit)
    }

    /// Expire records old enough and no longer needed by consumers.
    pub fn expire(&mut self, now: u64, retention_seconds: u64) -> ExpiryReport {
        let cutoff = now.saturating_sub(retention_seconds);
        let mut report = ExpiryReport::default();
        for (stream, records) in self.store.streams_mut() {
            let completed = self.checkpoints.completed_through(stream);
            let before = records.len();
            records.retain(|event| !eligible(event.timestamp, event.sequence, cutoff, completed));
            let count = before - records.len();
            if count != 0 { report.removed.insert(stream.clone(), count); }
        }
        report
    }
}
