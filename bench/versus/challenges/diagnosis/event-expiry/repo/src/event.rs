/// One immutable record in a stream. Times are seconds in the caller's clock.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Event {
    pub sequence: u64,
    pub timestamp: u64,
    pub payload: String,
}

impl Event {
    pub fn new(sequence: u64, timestamp: u64, payload: impl Into<String>) -> Self {
        Self { sequence, timestamp, payload: payload.into() }
    }
}
