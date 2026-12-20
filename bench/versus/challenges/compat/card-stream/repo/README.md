# Cardstream

A small offline contact sync utility for partner exports. It implements **the
subset below**, not all versions or extensions of the vCard standard. Records
are individually recoverable: one damaged record must not discard later ones.

## Wire format

Input is UTF-8 bytes, delivered in arbitrary chunks (even inside a multibyte
character or CRLF). Physical lines end in CRLF, including the final line. A
physical line beginning with a space or tab continues the preceding line: the
line break and exactly the first whitespace byte are removed. A continuation
without a preceding line is malformed. Multiple records can appear in sequence.
Each is delimited by `BEGIN:VCARD` and `END:VCARD` (case-insensitive).

A content line is `[group.]NAME[;PARAM=value[,value...]]:value`. Group,
property and parameter names use ASCII letters, digits and hyphens. Property
and parameter names are case-insensitive and stored uppercase; group spelling
is preserved. A parameter value containing comma, semicolon or colon is quoted
with double quotes, and a comma outside quotes separates parameter values.
Parameter keys cannot repeat; quotes do not contain literal quotes. `ENCODING`
may be `TEXT` (default), `BASE64`, or `QUOTED-PRINTABLE` (case-insensitive).
The latter two decode UTF-8 bytes into the value text before text unescaping;
quoted-printable uses `=HH` bytes only (no soft breaks). Encoding is a transport
option, not retained in the parsed properties. Other parameters are preserved.

In values, `\n` or `\N` means newline, and `\,`, `\;` and `\\` mean the
literal punctuation. Unknown or incomplete escapes are malformed. `N` and
`ADR` are structured: unescaped semicolons separate components, including
empty components; escaped semicolons belong to a component. All other property
values are a single string. Repeated properties and their order are retained.
Group names do not turn identity properties into ungrouped identity fields.

Every record requires exactly one ungrouped nonempty UID and exactly one
ungrouped REV, a nonnegative decimal integer. An optional ungrouped STATUS is
`ACTIVE` or `DELETED`, at most once; missing means active. The parser reports
errors in `ParseResult.errors` and skips an invalid record; it resumes at the
next BEGIN. A nested BEGIN discards the incomplete record and starts a new one.
Malformed lines outside records, unexpected END and an unfinished record are
also errors. Each nested BEGIN and each malformed physical line is a separate
error; otherwise no detailed wording or count is part of the interface, except
clean input produces no errors.

## Python API

`parse_chunks(iterable_of_bytes)` returns a `ParseResult` with `.cards` and
`.errors`. Each `Card` has `.properties` in arrival order, `.uid`, `.rev`,
`.deleted`; a `Property` has `.name`, `.group`, `.params` (mapping uppercase
keys to tuples of strings), and `.value` (string or tuple for N and ADR).
`write_cards(cards)` returns canonical bytes. It sorts properties by group then
name (stable for duplicates), uppercases names, sorts parameter names, quotes
parameter values where needed, escapes values, uses CRLF, and folds lines to at
most 75 UTF-8 bytes including the leading space of continuation lines. It never
splits a UTF-8 character. The writer uses plain text, not transfer encodings.
Parsing a canonical output must reproduce the same properties modulo this sort;
writing it again is byte-identical. An empty collection writes empty bytes.

`ContactStore.merge(cards)` applies records in order, keeping the highest REV
for each UID; an equal or lower REV leaves the existing record unchanged,
including a tombstone. A higher active revision may restore a deleted contact.
The return value counts records actually changed. `active()` returns live cards
sorted by UID. `save(path)` and `load(path)` persist both live records and
revisioned tombstones as JSON; loading a nonexistent path gives an empty store.

## Incremental sync v2

Sites exchange ordered changes instead of copying complete stores. Each accepted
change (including a delete or a newer revision received from another site) is
appended to a local journal with sequence numbers 1, 2, ... . Ignored stale or
equal revisions do not consume a sequence number. Journal entries are snapshots,
not live references. `merge(cards)` validates the entire iterable first: any
invalid card raises ValueError and leaves records and journal unchanged.

`store.delta(after, limit)` returns a JSON-serializable object
`{"from": after, "through": N, "changes": [{"seq": S, "card": CARD}, ...]}`.
`after` is an integer cursor in 0..current local sequence, `limit` is a positive
integer, and `CARD` is the existing `Card.as_dict()` representation. Include up
to `limit` contiguous entries strictly after `after`, including tombstones and
multiple versions of the same UID. `through` is the last returned sequence or
`after` for an empty page. A caller can resume with `through`; snapshots must
not change if the caller mutates the returned object. Bad cursors or limits
raise ValueError.

`store.apply_delta(peer, page)` applies a page atomically and returns the number
of local records changed. `peer` is a nonempty string identifying the source;
its cursor starts at 0 and is persisted. A new page must start at that cursor,
contain strictly contiguous sequence numbers, and have a matching `through`.
All cards must be valid, even if their versions are stale locally. Valid but
stale/equal changes still advance the peer cursor; only accepted local changes
enter the local journal. A wholly old page (`through` at or before the saved
cursor) is a harmless replay returning zero, after validating its structure and
cards. Gaps, partial overlaps, invalid pages or invalid peer names raise
ValueError and change neither the cursor nor records/journal. A peer cursor is
independent of the local journal and of other peers. Use the same peer name only
for the same upstream journal; no automatic peer identity/reset is provided.

Saving uses a versioned JSON object `{"format": 2, "records": [...],
"journal": [{"seq": N, "card": CARD}, ...], "peers": {"name": N}}`.
Sequence numbers in the journal are contiguous starting at 1. Records represent
the latest accepted revisions, including tombstones; the journal must reproduce
those records when replayed. `load` accepts the earlier unversioned JSON list of
cards, migrating it deterministically by UID into a journal on the next save.
Malformed JSON, invalid card data, missing/extra/wrong-typed required fields,
noncontiguous journals, inconsistent records, duplicate UIDs, invalid peer
cursors and unsupported versions raise ValueError. Saving atomically replaces
the state file; a failed save must leave the old file intact. No cross-process
locking is promised.

## Command line

`python -m cardstream import STATE.json INPUT.vcf` imports valid cards and saves
the store even if other records are invalid. It prints `N cards, M changed, E
errors` and exits 1 when parsing reported errors, otherwise 0. Errors also go
to stderr. `python -m cardstream export STATE.json OUTPUT.vcf` writes canonical
live contacts in UID order. `python -m cardstream delta STATE.json PAGE.json
--after N --limit N` writes a JSON delta page, and `python -m cardstream apply
STATE.json PEER PAGE.json` validates and applies a page, saves state, and prints
`M changed`. I/O, malformed state/page and invalid cursor errors exit 2. Run the integration
suite with `python -m unittest discover -s tests -v`. The tool does not use network services.
