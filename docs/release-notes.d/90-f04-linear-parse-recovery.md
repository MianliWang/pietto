### Parse recovery no longer slows quadratically on three error shapes

Every command that parses Pietto source, `check` and `pietto lsp` among
them, now recovers from three shapes of syntax error in time that grows
with their length, where `0.2.4` took time that grew with its square, or
faster: a long run of the operands of a `union all:` block, such as
`from` repeated there, or of the lines of a `check`, `where`, `having:`
or `qualify:` body, written without their line breaks; and one bad line
repeated in a query, set operation, relationship or window body. This
lifts the known limitation of `0.2.4` on `from` repeated inside a
`union all:` block. Other errors repeated many times can still take
longer than in `0.2.3`, such as many `source` lines that each end after
their `=`. The diagnostics do not change.
