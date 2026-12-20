use std::collections::BTreeMap;
use crate::Event;

#[derive(Default)]
pub(crate) struct Store {
    streams: BTreeMap<String, Vec<Event>>,
    // Kept even when a stream is empty, so sequence numbers cannot be reused.
    last_sequence: BTreeMap<String, u64>,
}

impl Store {
    pub fn append(&mut self, stream: &str, event: Event) {
        let last = self.last_sequence.entry(stream.to_owned()).or_default();
        assert!(event.sequence > *last, "sequence must increase");
        *last = event.sequence;
        self.streams.entry(stream.to_owned()).or_default().push(event);
    }

    pub fn read_after(&self, stream: &str, sequence: u64, limit: usize) -> Vec<Event> {
        self.streams.get(stream).into_iter().flatten()
            .filter(|event| event.sequence > sequence).take(limit).cloned().collect()
    }

    pub fn streams_mut(&mut self) -> impl Iterator<Item = (&String, &mut Vec<Event>)> {
        self.streams.iter_mut()
    }
}
