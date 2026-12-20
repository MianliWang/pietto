### Read long configuration keys within bounded memory, stack and time

Some inputs in `pietto.toml` or in a package's `pietto-package.toml` ended
the process, or kept it busy, instead of returning an error.

- One dotted key of many parts made the configuration parser copy every
  prefix of the key. A key of 16,000 parts, 32 KB of text, exhausted 3 GiB,
  also when `pietto fetch` read the manifest of a correctly pinned stream.
- Dotted keys under a table header of many parts made it copy the header
  for each key. A header of 8,000 parts with 8,000 dotted keys below it,
  110 KB of text, exhausted 3 GiB.
- A table header of 800,000 parts, 1.6 MB of text, overflowed the stack.
- Each line below a table header of many parts walked the header again. A
  manifest of 1 MB kept `pietto fetch` busy for more than 20 minutes.

The parser now keeps one record for each dotted key, of the key's own
parts, releases its nesting records without recursion and reads the lines
below a header in time proportional to their text: that manifest takes
about two seconds. Accepted configurations and the errors of refused ones
are unchanged.
