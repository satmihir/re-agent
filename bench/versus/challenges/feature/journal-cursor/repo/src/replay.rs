use std::io::{self, BufRead};
use crate::record::{decode, Entry};

/// Replay every non-empty record in file order, returning the number delivered.
/// Invalid input or a read error stops replay and is returned to the caller.
pub fn replay<R, F>(reader: R, mut apply: F) -> io::Result<usize>
where
    R: BufRead,
    F: FnMut(&Entry),
{
    let mut count = 0;
    for (index, line) in reader.lines().enumerate() {
        let line = line?;
        if line.is_empty() { continue; }
        let entry = decode(&line, index + 1)?;
        apply(&entry);
        count += 1;
    }
    Ok(count)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Cursor;

    #[test]
    fn replay_in_file_order() {
        let mut events = Vec::new();
        let count = replay(Cursor::new("4\tcreated\n\n9\tupdated\n"), |e| {
            events.push((e.sequence, e.payload.clone()));
        }).unwrap();
        assert_eq!(count, 2);
        assert_eq!(events, [(4, "created".into()), (9, "updated".into())]);
    }

    #[test]
    fn reports_invalid_line() {
        let err = replay(Cursor::new("1\tok\nwrong\n"), |_| {}).unwrap_err();
        assert_eq!(err.kind(), io::ErrorKind::InvalidData);
        assert!(err.to_string().contains("line 2"));
    }
}
