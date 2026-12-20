use event_journal::{Event, Journal};

// A single ingest stream with out-of-order timestamps, as can happen after a retry.
#[test]
fn single_reader_batches_match_retention_policy() {
    for &(now, window, checkpoint) in &[(100u64, 20u64, 0u64), (150, 40, 2400), (200, 0, 9000), (50, 100, 5000)] {
        let mut journal = Journal::new();
        let mut expected = Vec::new();
        for seq in 1..=10_000u64 {
            let event = Event::new(seq, (seq * 41) % 250, format!("event-{seq}"));
            journal.append("metrics", event.clone());
            if event.timestamp > now.saturating_sub(window) || seq > checkpoint {
                expected.push(event);
            }
        }
        journal.checkpoint("metrics", "rollup", checkpoint);
        assert_eq!(journal.expire(now, window).total(), 10_000 - expected.len());
        assert_eq!(journal.read_after("metrics", 0, usize::MAX), expected);
    }
}
