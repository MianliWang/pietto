### Emit a text range that PostgreSQL accepts

In a PostgreSQL project, an inclusive range whose lower bound is a `Text`
literal or a `Text` parameter, such as `"a" <= name <= "m"`, passed `check`
and emitted `VERIFIED` SQL that the server refused as a syntax error
(SQLSTATE 42601, `syntax error at or near "COLLATE"`). PostgreSQL takes the
collation of a lower bound only in parentheses.

| Entry | Before | Now |
| --- | --- | --- |
| A `Text` range with a literal or parameter lower bound in PostgreSQL project SQL, both literal policies | `x BETWEEN CAST(... AS pg_catalog.text) COLLATE "C" AND ...` | `x BETWEEN (CAST(... AS pg_catalog.text) COLLATE "C") AND ...` |

Every other statement keeps its SQL: ranges of other types, a `Text` range
from a field or a call, a half-open chain such as `"a" <= name < "m"`,
single files and the other targets. A bundle or saved job of such a query
from an earlier build does not load under this one, as for any new build;
compile the query again.
