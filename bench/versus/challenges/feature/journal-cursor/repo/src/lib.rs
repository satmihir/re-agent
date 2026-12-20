//! Reader for a line-oriented application event journal.
//!
//! Each non-empty line contains a decimal sequence, a tab, and a non-empty
//! payload. Sequence numbers are assigned by the event producer.

pub mod record;
pub mod replay;
