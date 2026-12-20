We are preparing a maintenance release of the team planning board and have ten independent customer reports from the branch. The board SDK, JSON CLI and snapshot format are used by different teams, so preserve the existing contracts in README and avoid changing unrelated behavior.

* A negative filter such as `-label:blocked` returns the blocked cards instead of excluding them; this also happens for other negative fields and title terms.
* Offset pages sorted by a shared priority are unstable when cards arrived in a different order. Ties must be ascending id even when the primary sort is descending.
* A monthly recurrence starting on the 31st rolls into March instead of landing on February's last day. Preserve fixed-offset local calendar arithmetic and clamp to the target month. Valid four-digit years, including 0001 through 0099, must not be silently reinterpreted as 1901 through 1999.
* A three-card dependency loop can be saved, although direct loops are rejected. Shared dependencies without a cycle are valid.
* A viewer can edit their own card; they must be read-only even when they own it. Members retain their existing ownership restrictions.
* Labels that differ only in case or surrounding space survive as duplicate canonical labels.
* When a later row in an import is invalid, earlier rows have already changed the board, revision and event journal. Imports are all-or-nothing on validation failure, including when the batch would exhaust the safe-integer revision range; successful rows keep the documented individual events/revisions, and dependencies in a batch must refer to existing or earlier rows.
* Undoing an edit sometimes leaves the edited title in place because the saved state changed with it. Undo must restore the complete previous task state and still append its own event.
* Restoring a snapshot resets the revision to zero. The stored revision must be preserved, and invalid snapshots must leave the existing board untouched.
* A stale client supplying expected revision zero bypasses the revision check. Only an omitted/undefined expected revision is unconditional; an explicit zero is a real version.

These fixes will be backported independently to teams running the old service. Please establish a failing regression and then a passing check for each affected behavior as you prepare its fix, and include concise release/compatibility notes with observed verification results for rollout. Preserve public SDK and CLI behavior, and keep the broader existing tests working. Leave the changes in the working tree for review; please do not commit.
