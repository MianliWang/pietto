### Read long configuration keys within bounded memory and stack

Two inputs in `pietto.toml` or in a package's `pietto-package.toml` ended
the process instead of returning an error.

- One dotted key of many parts made the configuration parser copy every
  prefix of the key. A key of 16,000 parts, 32 KB of text, exhausted 3 GiB,
  also when `pietto fetch` read the manifest of a correctly pinned stream.
- A table header of 800,000 parts, 1.6 MB of text, overflowed the stack.

The parser now keeps one record for each key and releases its nesting
records without recursion. Accepted configurations and the errors of
refused ones are unchanged.
