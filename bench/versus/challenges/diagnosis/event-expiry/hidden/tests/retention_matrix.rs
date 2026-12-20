use event_journal::{Event, Journal};

fn sequences(j: &Journal, stream: &str) -> Vec<u64> {
    j.read_after(stream, 0, usize::MAX).iter().map(|e| e.sequence).collect()
}

#[test]
fn slow_reader_holds_only_its_unprocessed_events() {
    for &(slow, fast) in &[(0, 8), (1, 8), (4, 7), (8, 8), (8, 20)] {
        for reverse in [false, true] {
            let mut j = Journal::new();
            for n in 1..=10 { j.append("a", Event::new(n, 10, format!("{n}"))); }
            let pair = if reverse { [("fast", fast), ("slow", slow)] } else { [("slow", slow), ("fast", fast)] };
            for (name, checkpoint) in pair { j.checkpoint("a", name, checkpoint); }
            let report = j.expire(100, 10);
            assert_eq!(report.total(), slow as usize, "slow={slow} fast={fast}");
            assert_eq!(sequences(&j, "a"), (slow + 1..=10).collect::<Vec<_>>());
        }
    }
}

#[test]
fn time_boundaries_and_checkpoint_advancement() {
    let mut j = Journal::new();
    for (n, time) in [(1, 50), (2, 51), (3, 49), (4, 50), (5, 50)] {
        j.append("a", Event::new(n, time, "payload"));
    }
    j.checkpoint("a", "one", 5);
    j.checkpoint("a", "two", 3);
    assert_eq!(j.expire(100, 50).total(), 2);
    assert_eq!(sequences(&j, "a"), vec![2, 4, 5]);
    j.checkpoint("a", "two", 5);
    assert_eq!(j.expire(100, 50).total(), 2);
    assert_eq!(sequences(&j, "a"), vec![2]);
    assert_eq!(j.expire(101, 50).total(), 1);
}

#[test]
fn independent_streams_and_removal_of_holds() {
    let mut j = Journal::new();
    for stream in ["a", "b", "c"] {
        for n in 1..=5 { j.append(stream, Event::new(n, 0, "x")); }
    }
    j.checkpoint("a", "slow", 1);
    j.checkpoint("a", "fast", 4);
    j.checkpoint("b", "fast", 3);
    let report = j.expire(0, 10);
    assert_eq!(report.removed.get("a"), Some(&1));
    assert_eq!(report.removed.get("b"), Some(&3));
    assert_eq!(report.removed.get("c"), Some(&5));
    j.remove_consumer("a", "slow");
    assert_eq!(j.expire(0, 10).removed.get("a"), Some(&3));
    j.remove_consumer("a", "fast");
    assert_eq!(j.expire(0, 10).removed.get("a"), Some(&1));
}

#[test]
fn batch_matches_reference_policy_across_passes() {
    let mut j = Journal::new();
    let mut expected = Vec::new();
    for n in 1..=80_000u64 {
        let time = (n * 37) % 401;
        let e = Event::new(n, time, format!("message-{n}"));
        j.append("batch", e.clone());
        expected.push(e);
    }
    for (now, slow, fast) in [(100u64, 0, 20_000), (220, 9_001, 35_000), (400, 28_000, 65_000), (500, 80_000, 80_000)] {
        j.checkpoint("batch", "reader-a", slow);
        j.checkpoint("batch", "reader-b", fast);
        let before = expected.len();
        expected.retain(|e| !(e.timestamp <= now.saturating_sub(80) && e.sequence <= slow.min(fast)));
        assert_eq!(j.expire(now, 80).total(), before - expected.len());
        assert_eq!(j.read_after("batch", 0, usize::MAX), expected);
    }
}
