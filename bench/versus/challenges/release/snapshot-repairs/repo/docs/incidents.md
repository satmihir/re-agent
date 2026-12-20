# Reports awaiting maintenance release

* A caller changed a nested label in a returned snapshot; a later snapshot had changed too.
* After checkpoint 9 and checkpoint 10, the archive selected 9 as the latest and wrote over 10.
* Two semantically identical JSON objects in different property order generated different content fingerprints.
* A null entry in a partner import was accepted, then restoring the archive failed while enumerating documents.
* A batch with a good revision followed by a conflicting one left the first revision in memory despite the error.
* Two revisions with the same timestamp compacted to the earlier revision, losing the later one.
* A query for a half-open interval included events exactly at the end.
* A support bundle accepted a member named `../records.jsonl`; unsafe names need rejection even when the member would otherwise be ignored.

These were reported independently and may be backported independently. See README for the public contract.
