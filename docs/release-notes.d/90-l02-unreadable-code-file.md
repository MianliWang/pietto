### An unreadable installed code file refuses the code identity

This is a correctness repair: as the
[compatibility policy](../spec/compatibility-policy-v1.md#correctness-and-fail-open-repairs)
asks, the release notes list it at the top (PL.144 (3)).

A pure install whose package holds a code file that cannot be read, such
as a directory named like a module (`*.py`), now refuses the installed
code's identity as a native install does and as a symlinked code file
already refused it: every call that reads the identity, such as
`compile_query`, `load_bundle` and `execute`, refuses with the detail
`COMPILED_CODE_ORIGIN`. Before, it failed on the `OSError` of the read,
which the execution API reported as the unclassified PIE-R1999. An install
whose code files can all be read keeps its identity.

| Code | Case | Before | After |
| --- | --- | --- | --- |
| PIE-R1005 | `compile_query` or `load_bundle` on a pure install whose package holds a `*.py` entry that cannot be read | PIE-R1999 | PIE-R1005 `COMPILED_CODE_ORIGIN` |
