# Fulfillment desk

The small `desk` package models orders, stock, invoices, members, assets,
tickets and projects using caller-owned dictionaries. Operations accept a sink
and an actor ID, validate and update their data, then record an audit event.
The return value, mutation, errors, event order, action and details are part of
the interface. A rejected operation emits no event. IDs and actor IDs are
strings; IDs may contain colons. See the tests for examples.

The current `MemorySink` in `desk/audit.py` provides both methods during the
migration. Older callers use `record(actor_id, action, 'type:id', details)`.
The new interface is `emit(action, *, actor, subject, details)`, where
`actor` is `{'kind': 'user', 'id': actor_id}` and `subject` is
`{'type': type_name, 'id': object_id}`. The action and details are unchanged.
The replacement service only provides `emit`, and it need not inherit from
`MemorySink`. Keep the bridge for external users of `record`; their IDs can
contain colons after the first separator. No event is needed for a rejected
operation. Run `python -m pytest -q` to check the existing suite.
