### A save on MySQL whose last batch is refused is no longer a complete capture

When the last batch of a result failed its checks on `mysql_rows`, for example on a NULL in a field declared
without `| None`, `save()` ended `FAILED`, but the workspace had recorded the end of the source. `inspect_job`
then showed no hole and an `observed_end` equal to the frontier, and `open_saved_read` and `verified_export` with
the scope `complete_capture` returned the batches before it as the whole result, with the rows of the refused batch
missing. The route now records the end of the source once the last batch passed its checks, as the PostgreSQL routes
do, and both calls refuse such a generation. `execute()` returned the same rows and the same error before and now;
its `outcome.source` is `INCOMPLETE` and no longer `EOF` for such a failure. A generation that an earlier release saved
keeps its record: check that the save ended `COMPLETED`.
