use event_journal::{Event, Journal};

#[test]
fn single_consumer_expiry_preserves_unprocessed_and_fresh_events() {
    let mut journal = Journal::new();
    journal.append("orders", Event::new(1, 20, "one"));
    journal.append("orders", Event::new(2, 90, "two"));
    journal.append("orders", Event::new(3, 10, "three"));
    journal.checkpoint("orders", "indexer", 2);
    assert_eq!(journal.expire(100, 30).total(), 1);
    let remaining = journal.read_after("orders", 0, 10);
    assert_eq!(remaining.iter().map(|e| e.sequence).collect::<Vec<_>>(), vec![2, 3]);
}

#[test]
fn streams_without_consumers_expire_by_age_and_pages_are_ordered() {
    let mut journal = Journal::new();
    for i in 1..=6 { journal.append("logs", Event::new(i, i * 10, format!("event-{i}"))); }
    assert_eq!(journal.expire(60, 35).total(), 2);
    assert_eq!(journal.read_after("logs", 3, 2).iter().map(|e| e.sequence).collect::<Vec<_>>(), vec![4, 5]);
    assert!(journal.read_after("other", 0, 10).is_empty());
    assert_eq!(journal.expire(60, 35).total(), 0);
}

#[test]
fn checkpoint_can_be_advanced_and_consumer_removed() {
    let mut journal = Journal::new();
    for i in 1..=4 { journal.append("a", Event::new(i, 1, "x")); }
    journal.checkpoint("a", "reader", 1);
    assert_eq!(journal.expire(10, 0).total(), 1);
    journal.checkpoint("a", "reader", 3);
    assert_eq!(journal.expire(10, 0).total(), 2);
    journal.remove_consumer("a", "reader");
    assert_eq!(journal.expire(10, 0).total(), 1);
}
