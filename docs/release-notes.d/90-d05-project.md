### Comparisons and expressions beside a JOIN

PostgreSQL and MySQL projects allow one `None` bound on an inclusive
comparison chain. The result is false if the other bound fails and NULL
otherwise. Both targets recognize `Timestamp(6)` source fields with the
existing microsecond contract.

In MySQL projects a JOIN can read a filtered query whose predicate uses
a conditional. Aggregates over a JOIN can use calls such as
`count(lower(r.label))`. Changing a comment or adding an unrelated definition
leaves their SQL unchanged. The checks on a joined WHERE or ON still apply.

MySQL single files combining ASOF and FULL JOIN now tolerate whole-line
comments, blank lines, CRLF and repeated spaces in the query. Both the
source form and emitted SQL still have to match a qualified example.
