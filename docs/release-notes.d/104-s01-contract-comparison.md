### Compare two source contracts offline

The standalone Linux tool accepts `pietto-import compare-contracts BEFORE
AFTER [KEYS]`. It reports source and field changes and flags affected
keys in a supplied baseline list. Without that list, key evidence stays
unknown. An ambiguous snapshot or an unknown key member is refused.
The tool reads no live schema and makes no changes to either input.
Build it from a checkout separately from the Python package.
