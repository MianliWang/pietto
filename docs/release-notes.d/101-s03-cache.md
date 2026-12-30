### Explain project batch cache decisions

The standalone Linux [`pietto-cache` tool](../../tools/pietto-review/CACHE.md#explain-a-hit-or-miss)
accepts `--explain-cache` to show the selected source count, the first
input change since the session's last eligible success and the reason
for reuse or recompilation. The option only adds detail to stderr.
Batch JSON, disk records and the default one-word status stay unchanged.
