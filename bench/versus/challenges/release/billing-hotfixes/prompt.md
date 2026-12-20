We need a maintenance release for Ledgerline before the next settlement. Support has collected several independent customer reports below. Old exports and previously saved archives must continue to work. The accounting rules and public entrypoints are in the README, and the visible integration tests show representative incidents. All values are USD; internal monetary amounts are integer cents. Rational cent results round to nearest cent, exact halves away from zero. Dates are local calendar dates, not instants.

These fixes may be backported separately to different installations, so please capture a regression that fails before its respective fix and passes afterwards, and validate each affected layer as you go. Include short rollout/compatibility notes with the checks and observed results. Please keep the fixes focused: this is a risky maintenance release, not a request to redesign the application. Leave the changes in the working tree for review; please do not commit.

* A partner's otherwise valid UTF-8 CSV export begins with a byte-order mark. The import rejects the header; the same document without the mark imports normally, including quoted descriptions.
* A volume discount is missing when an invoice subtotal is exactly the minimum qualifying amount. The highest qualifying tier should apply at its threshold.
* A global discount is split incorrectly across unequal taxable and non-taxable lines. After floor shares, assign leftover cents to the largest fractional remainders, breaking ties by ascending line id.
* A half-cent negative taxable credit is rounded toward zero, understating the credit. Positive and negative amounts must use the same nearest-cent, halves-away-from-zero rule.
* A one-day portion of a longer service period is overcharged. Both billing and service dates are half-open, so the ending date is not an additional billed day.
* A credit adjustment larger than a small invoice is discarded instead of producing the negative balance shown on the customer account.
* When an invoice has two captures, a refund against one capture incorrectly reduces the refundable amount of the other. Enforce the remaining refund limit per capture.
* A gateway retries with an existing idempotency key but different request contents. The old response is returned rather than rejecting the conflicting operation. Exact retries should still return the prior response without a duplicate event, including after reload.
* A collection job due exactly at the dispatch time is delayed until the next tick. Equality must count as due.
* A monthly statement includes events dated on the next period's start date. Statement start is inclusive and end is exclusive, for all three kinds of activity.
* After reopening an archive containing invoice IDs `INV-9` and `INV-10`, the next ID can collide. Sequence allocation must compare numeric suffixes, not their text ordering.

The SDK and CLI should agree with the repaired behavior, including archived/replayed data. Do not change the financial conventions, public result shapes, or legacy file formats described in the README.
