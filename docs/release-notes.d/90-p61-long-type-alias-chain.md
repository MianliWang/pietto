### Check a long chain of type aliases in little time and memory

A project command follows each type alias to its base. For a chain such as
`type Cents = Amount` and `type Amount = Int` it recorded, for every alias,
each alias after it, and wrote all of this into a private report that no
command reads. A chain of twice the length took four times as much.

The types of a chain now share these records, and the report is written only
when it is read. `check --project` on one chain:

| Aliases | Before | Now |
| --- | --- | --- |
| 100 | 0.2 s, 57 MiB | 0.1 s, 45 MiB |
| 300 | 0.7 s, 146 MiB | 0.2 s, 48 MiB |
| 1,400 | 14 s, 2.1 GiB | 1 s, 76 MiB |

The other project commands and the editor do the same work less often, and
every answer stays as it was; with many fields of such types, `emit-sql`
gains less than `check`. A single file still refuses a chain of more than 988
aliases, each naming one declared after it, with `PIE-S2006`; a project of
`schema_version = 2` or `4` does not.
