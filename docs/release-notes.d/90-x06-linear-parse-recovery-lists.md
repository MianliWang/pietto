### Parse recovery no longer slows quadratically on comma lists and declarations

Every command that parses Pietto source, `check` and `pietto lsp` among
them, now recovers from two more shapes of syntax error in time that
grows with their length, where `0.2.5` took time that grew with its
square: a bad token after each item of a comma list, such as `a b, `
repeated in an `order by`, `group by` or `partition by` line, a select
or `let` line, an `in (...)` list, the arguments of a call or a type,
the parameters of a relationship, an import or export list, an enum
line, the fields of a `unique` or `index` declaration or a one-line set
operation; and a run of declarations that each end early, such as many
`source` lines that each end after their `=`. This lifts the known
limitation of `0.2.5` on such repeated errors. The diagnostics do not
change.
