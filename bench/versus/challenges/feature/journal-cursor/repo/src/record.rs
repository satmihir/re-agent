use std::io::{self, ErrorKind};

#[derive(Debug, PartialEq, Eq)]
pub struct Entry {
    pub sequence: u64,
    pub payload: String,
}

/// Decode a single record; callers supply the one-based line for diagnostics.
pub fn decode(line: &str, line_number: usize) -> io::Result<Entry> {
    let bad = || io::Error::new(ErrorKind::InvalidData, format!("invalid journal record at line {line_number}"));
    let (sequence, payload) = line.split_once('\t').ok_or_else(bad)?;
    if sequence.is_empty() || !sequence.bytes().all(|b| b.is_ascii_digit()) || payload.is_empty() {
        return Err(bad());
    }
    let sequence = sequence.parse::<u64>().map_err(|_| bad())?;
    Ok(Entry { sequence, payload: payload.to_owned() })
}
