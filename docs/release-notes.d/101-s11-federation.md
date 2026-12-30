### Test multi-table reports on synthetic snapshots

The standalone Linux [federation experiment](../../tools/pietto-review/FEDERATION.md#run-a-synthetic-join)
now accepts two to four approved SQLite inputs. It evaluates inner and
left integer joins, filters, grouped counts, sums and extrema, and sorts
projected results. Repeated reads of one relation require identical
approved bytes. The tool refuses oversized intermediate results and
possible integer sum overflow. Snapshot coordination remains caller
attested. No live providers are contacted.
