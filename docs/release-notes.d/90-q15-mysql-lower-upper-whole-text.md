### MySQL `lower` and `upper` return the whole text

MySQL's `LOWER` and `UPPER` write each changed letter over the text that they
read. Under the server's default `utf8mb4_0900_ai_ci`, the other `utf8mb4_0900`
collations and the two `unicode_520` ones, a letter whose pair is longer in
UTF-8 ends the text there, without a warning. On MySQL 8.4.12 `LOWER('ȺBC')` is
`ⱥ`, and `UPPER('ɑ')` is empty. `Ⱥ` and `Ⱦ` do that to `LOWER`, and 17 letters
to `UPPER` (8 of them under `unicode_520`):
`ȿ`, `ɀ`, `ɐ`, `ɑ`, `ɒ`, `ɜ`, `ɡ`, `ɥ`, `ɦ`, `ɪ`, `ɫ`, `ɬ`, `ɱ`, `ɽ`, `ʇ`, `ʝ`
and `ʞ`. Pietto wrote the bare functions, so a result, a key or a condition
with `lower` or `upper` could read a shortened text.

MySQL SQL now returns the whole text, with the pair that MySQL's own function
gives for every letter. A project replaces those letters by their pairs before
the call, and for `upper` of a column only where the function returned fewer
characters than it read. A single file, whose columns may have any character
set and collation, makes that test for both functions and then asks the
server's function again, with room for the longer letters. The bare function
stays where the value cannot hold such a letter: a literal without one, an
`Int` written as `Text`, and a text from the same function, in a single file
only where no other text that may bring its own collation is joined to it.
PostgreSQL, DuckDB and SQLite SQL do not change.

MySQL's functions also write over the text that another part of the query
reads: once MySQL had merged a relation into its reader, `upper(y) == y` over a
computed column such as `y = concat(name, "x")` was true for every row, and
`where upper(y) != y` returned none. Both functions now read a copy.

What changes for a program that uses `lower` or `upper` on MySQL:

- its SQL text is longer, and the server does more work: over a million texts of
  19 characters, a sum of the results' lengths took about 0.7 s where it took
  0.4 s, a sort 1.4 s where it took 1.0 s, and a join 2.3 s where it took 1.2 s.
  The sum over texts of 125 characters took up to 2.8 s where it took 1.0 s, and
  over 19 characters with such a letter in every text up to 3.2 s;
- in a single file, `upper` is a `LONGTEXT`, and MySQL counts distinct ones more
  slowly: counting the distinct values of a relation's column that is
  `upper(email)` took 5.7 s where it took 1.1 s;
- a functional index on `(LOWER(email))` no longer serves
  `lower(email) == "a@b.c"`: create it on the expression that Pietto writes. In
  a single file MySQL refuses such an index for `upper`;
- in a single file, `upper` of a text that holds such a letter and is longer
  than an eighth of `max_allowed_packet` (8,388,608 characters by default) fails
  with error 1411, and `lower` does where its result is longer than the packet.
  The message says `Pietto: upper() of a text too long for max_allowed_packet`;
- a chain of relations that each apply such a function to the column of the one
  before is refused earlier, as the SQL holds the column several times: in a
  single file the sixth relation with `v = lower(v)` or `v = upper(v)` and the
  third with `v = lower(upper(v))` (PIE-B1000), and in a project the seventh
  with `v = upper(v)` (PIE-B1007). Apply the function once;
- MySQL no longer makes an outer JOIN an inner one for a condition that is
  `None` without the row only through `upper`, or in a single file `lower`,
  such as `where upper(c.name) == "A"` after `left join c`, or
  `where c.key == "a"` where `c` is a relation with `key = lower(name)`. The
  rows are the same, but MySQL then reads the tables in the order of the JOIN;
  use `inner join` where only matches are wanted.

The last point also held before for `lpad`, `coalesce`, `nullif`, `same_value`,
`round` of a Float and `a if c else b`, and for an `or` whose operands read two
tables that the relation joins. It holds too for a division that now fails for a
zero divisor. In a single file with such a condition and a
window function, an `any` that reads a constant column of the relation behind
the JOIN, such as `seen = 1`, could be false for every row. The SQL now ends
that relation with `LIMIT 18446744073709551615`, also for `lower` and `upper`,
and also where the condition reads such a function through a column of the
relation.

See [Language](../language.md).
