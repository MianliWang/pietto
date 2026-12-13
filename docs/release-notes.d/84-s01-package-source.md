### A dependency's `source` and the package stream

A `[[dependencies]]` entry of a package manifest, in schemas 1 to 3, may now
name a `source`: an https location such as `https://pkgs.example/streams`,
under which the dependency's stream is the file named by its pin. Every
command that reads the package tree checks its spelling, and only
`pietto fetch --sources` reads the location. Two entries of one manifest that differ only in their `source` now
conflict, and the conflict names each `source` after the entry's resolved
path (`resolved='deps/geo' source='https://pkgs.example/streams'`).
[Projects and packages](../project-package.md#laying-out-a-package-root-project)
gives the grammar and a standard-library script, `package_pack.py`, that
writes a package's stream: the one file whose SHA-256 is the package's pin.
A manifest without `source` reads exactly as before. `0.2.6` and earlier
refuse a manifest whose entry has a `source`, even in a package placed by
hand.

| Case | Before | After |
| --- | --- | --- |
| an entry with a valid `source` | `config_schema`: `Package manifest dependencies[N] contains unsupported key: source.` | accepted; only `pietto fetch --sources` reads the location |
| an entry with an invalid `source` | the same `config_schema` | `config_schema`: `Package manifest dependencies[N].source is not a valid https location: <reason>.`, or `... .source must be a string when present.` for a value that is not a string |
| two entries that differ only in `source` | the same `config_schema` | `project_path`: `Dependency conflict (non-identical dependency occurrences converge on one authority): ...`, naming each `source` |
