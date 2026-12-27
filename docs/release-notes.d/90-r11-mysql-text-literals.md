### Keep two texts of a MySQL statement apart whatever the connection's collation

Where MySQL asks whether two expressions of a statement are one, it compares
their literals under the collation of the connection, which an ordinary client
sets to one that ignores case and accents. A `COLLATE` around the literals does
not count there. So the SQL of a single file could give other rows than
PostgreSQL's over the same data, columns in `utf8mb4_0900_bin` included:
`"A" <= a <= "a"` became `a = 'A'`, and a statement that groups by
`coalesce(b, "a")` and `coalesce(b, "A")` grouped by one of them.

A single file's statement now writes its texts that come from no column so that
MySQL keeps them apart, where two of its Text literals that a utf8mb4 collation
holds equal are the bounds of one range or stand at the same place of two
expressions that are otherwise equal to MySQL, which reads `not (p and q)` as
`not p or not q` and `1.50` as `1.5`, or in Pietto's SQL, where `price > ratio`
and `Float(price) > ratio` are one test. `"A"` is then
`JSON_VALUE('["A", 1]', _utf8mb4'$[0]' RETURNING CHAR(1))` and `Text(n)` is
`JSON_VALUE(JSON_QUOTE(CONCAT(n)), _utf8mb4'$' RETURNING CHAR(255))`. A value that a row
computes from such a text takes MySQL about 0.7 microseconds more for each of
them; a comparison with a column reads the same keys of an index. The statements
of `emit-sql --kind check` do the same. Every other statement keeps its plain
literals: labels beside a test, such as `"Paid"` shown where `status == "paid"`
filters, count for nothing, nor do literals that every collation tells apart,
such as `"paid"` and `"open"`. A literal beside an enum, `UUID` or `Bytes`
column counts too: `y == "A"` and `y == "a"` over a `Bytes` field are two keys.
The SQL needs no
`SET NAMES utf8mb4 COLLATE utf8mb4_0900_bin` before it. See
[MySQL texts without a column](../language.md#mysql-texts-without-a-column).

A Text literal beside a `Json` value has no single-file MySQL SQL any more. MySQL compares
such a text with that of a JSON string, so `payload == "{}"` found no empty object, which
PostgreSQL finds in a `jsonb` column. Two `Json` values compare as before.

Two costs come with the new form. MySQL joins a text written apart only with a
column in `utf8mb4` or `utf8mb3`: `concat`, `coalesce` and a conditional that
join one with a column in `latin1`, `cp1251`, `gbk`, `ascii` or a like character
set end in error 1267 or 1270, where MySQL answered before, if another table or
query of the file computes the text, or if it holds one of two such literals.
Declare the column in `utf8mb4`, or use a project. And over a connection whose
character set is `binary` (`SET NAMES binary`) MySQL makes no JSON value (error
3144).

| Surface | Program | Before | Now |
| --- | --- | --- | --- |
| SQL | single-file MySQL `"A" <= a <= "a"` | `` `a` BETWEEN 'A' AND 'a' `` | `` `a` BETWEEN JSON_VALUE('["A", 1]', _utf8mb4'$[0]' RETURNING CHAR(1)) COLLATE utf8mb4_0900_bin AND JSON_VALUE('["a", 2]', _utf8mb4'$[0]' RETURNING CHAR(1)) COLLATE utf8mb4_0900_bin `` |
| SQL | single-file MySQL `payload == "{}"`, also `in`, a chain and `same_value`, over a `Json` field | `` `payload` = '{}' COLLATE utf8mb4_0900_bin ``, which is true for no object | PIE-B1000: `MySQL compares a Json value with a quoted text as a JSON string` |
