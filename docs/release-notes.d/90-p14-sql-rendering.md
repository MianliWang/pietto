### Reject incomplete SQL nodes before returning an artifact

The PostgreSQL and MySQL renderer now reports missing operands, incomplete
reads and inconsistent column counts through its existing error path.
The SQL byte limit still has its own refusal. For MySQL `first` and `last`,
the renderer and byte verifier each derive their own ranking layout once per
stage. Guarded `NOT IN` resolves its input column once while retaining all
three reads and their separate source ranges.
