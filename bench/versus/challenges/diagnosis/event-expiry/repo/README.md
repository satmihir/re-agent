# Event journal

An in-memory model of the retention policy used by an event ingestion service. Each event has a stream-local, increasing sequence number and a timestamp in whole seconds. Applications append events, register consumers, record their checkpoints, and periodically call `Journal::expire`. The store can then return a page after a sequence number.

A checkpoint is the last sequence a consumer has finished processing, not the next sequence to read. A retention pass at time `now` makes events at or before `now - retention_seconds` eligible, saturating at zero; it may remove an eligible event only after **every registered consumer of that stream** has processed it. If there are no registered consumers, age alone determines eligibility. A checkpoint of zero means no events processed. Streams and their consumers are independent; removing a consumer releases its hold. Events not yet old enough must remain even when all consumers have passed them. Retention uses event timestamps rather than insertion order.

Sequences are positive and strictly increasing on each stream. Callers must not move an individual checkpoint backwards. Checkpoints may be recorded beyond the current end of a stream. This implementation is single-threaded; coordinating concurrent writes is the caller's responsibility. The `ExpiryReport` counts removals per pass, not cumulative removals.

Run all unit and integration tests offline: `cargo test --offline`.
