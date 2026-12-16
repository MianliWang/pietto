# Review a finite event trace

Use [`pietto-import replay-events`](../../../tools/pietto-review/STREAM.md)
to count events per key in fixed windows. Read one ordered JSON file in
the separate Linux tool. Align windows to the Unix epoch in integer
milliseconds, including the start and excluding the end. Only an explicit,
nondecreasing watermark shared by all keys can settle a window. It must
reach the window end plus the supplied lateness allowance.

Keep each stable ID for the entire trace. Retrying an add or retraction
leaves counts unchanged. A retraction uses the original key and event time.
Record a late change while the window is open and leave settled rows intact.
Reject conflicting identities, unknown retraction targets, regressing
watermarks, overflow or excess input without returning partial counts.

Retain the decision for every arrival. List pending and settled windows
separately, including those reduced to zero. Compare against independent
counts over the input before each window's first closing watermark.
End of file leaves open windows pending. The tool owns no subscription,
durable state or checkpoint. [Finite SQL result delivery](../../execution.md)
keeps its existing lifecycle.
