### The compatibility policy

The [compatibility policy](../spec/compatibility-policy-v1.md) is a new
public contract, which holds from `0.2.3`, the freeze release. It states
what a later `0.2.x` release may change and what stays:

- An input may gain optional keys; an output gains a member only in a
  parallel schema version that a caller chooses.
- Diagnostic codes, severities, locations and the locked orders stay, and
  a code is never reused; the texts of diagnostics may change.
- The CLI's subcommands, options, option values, defaults, positional
  arguments, mutual exclusions, exit codes and `pietto X.Y.Z` form of
  `--version` stay; its help descriptions may change. A documented
  abbreviation such as `--fo` or `--proj`, and every abbreviation unique
  in `0.2.3`, keeps selecting its option: a new option never makes one
  ambiguous.
- The same source, target, option values and inputs give the same SQL
  bytes, except for a correctness or fail-open repair, listed at the top of
  its release notes and authorized item by item where it changes public
  SQL, and a security repair, also listed at the top of its release notes,
  where an embargo may delay the listing until disclosure. The default
  compile keeps the authored forms and orders that the page and the
  language reference state, such as `not in` never an ANTI JOIN, a
  correlated read never decorrelated, a condition never moved to WHERE
  and the authored JOIN order.
- The page names the public Python names and module boundary, the classes
  of the schema identifiers, the binding of bundles and saved jobs to the
  installed code, the accepted target releases, which are only added to,
  how an extra's pin may move, the alpha surfaces, the breaking releases,
  and the Rust stage's parity reference, which binds that stage only and
  promises no compatibility across versions before `1.0`.

No output changes.
