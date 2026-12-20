use journal_cursor::replay::{replay, replay_after};
use std::io::{self, Cursor};

#[test]
fn filters_strictly_and_keeps_file_order_and_duplicates() {
    let data = "2\ta\n5\tb\n4\tc\n5\td\n9\te\n1\tf\n";
    let mut found = Vec::new();
    let count = replay_after(Cursor::new(data), Some(4), |e| found.push((e.sequence, e.payload.clone()))).unwrap();
    assert_eq!(count, 3);
    assert_eq!(found, [(5, "b".into()), (5, "d".into()), (9, "e".into())]);
    let mut all = Vec::new();
    let mut legacy = Vec::new();
    assert_eq!(replay_after(Cursor::new(data), None, |e| all.push(e.sequence)).unwrap(), 6);
    assert_eq!(replay(Cursor::new(data), |e| legacy.push(e.sequence)).unwrap(), 6);
    assert_eq!(all, legacy);
}

#[test]
fn boundaries_and_missing_checkpoint() {
    let data = "0\tzero\n3\tthree\n18446744073709551615\tlast\n";
    let mut found = Vec::new();
    assert_eq!(replay_after(Cursor::new(data), Some(2), |e| found.push(e.sequence)).unwrap(), 2);
    assert_eq!(found, [3, u64::MAX]);
    assert_eq!(replay_after(Cursor::new(data), Some(u64::MAX), |_| panic!("delivered")).unwrap(), 0);
    assert_eq!(replay_after(Cursor::new(""), None, |_| panic!("delivered")).unwrap(), 0);
}

#[test]
fn skipped_bad_record_still_errors_and_earlier_events_were_delivered() {
    let mut events = Vec::new();
    let err = replay_after(Cursor::new("9\tgood\n1\t\n10\ttoo late\n"), Some(5), |e| events.push(e.sequence)).unwrap_err();
    assert_eq!(events, [9]);
    assert_eq!(err.kind(), io::ErrorKind::InvalidData);
    assert!(err.to_string().contains("line 2"));
}
