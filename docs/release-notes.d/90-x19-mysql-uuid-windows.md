### Read MySQL UUID results from value windows

The MySQL rows route can now read a UUID returned by `lag`, `lead`,
`first_value`, `last_value` or `nth_value`, including through a later
projection. MySQL can describe these results as variable-length binary
data. Such a result used to fail with `PIE-R3005`. Pietto checks the
value's origin, the reported width and the actual bytes. A source still
requires `BINARY(16)`.
