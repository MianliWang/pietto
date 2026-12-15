### MySQL project rounding preserves ties and Decimal result widths

`round(price, 1)` rounds a Decimal halfway between two tenths away
from zero. Both literal policies return the same precision and scale,
including when a carry adds a whole digit. For example, rounding
`9999999.99` of type `Decimal(9, 2)` to tenths gives `10000000.0`.

`round(ratio)` rounds a Float field or literal to the nearest whole
number. A literal can have one leading sign. For example, `round(-2.5)`
gives `-3.0`. The generated formula reads the operand several times,
so a nested Float call stays blocked with PIE-B1003.

### MySQL projects accept typed UUID parameters

`where identifier == wanted` compares the binary UUID field with
`UUID_TO_BIN(?, 0)` when `wanted` is a UUID parameter. The field remains
unchanged, and each read binds the corresponding canonical UUID in SQL
order. A direct SELECT item can return a parameter as an Arrow UUID,
including a nullable parameter. The driver checks its parameter origin,
binary metadata and sixteen-byte width.
