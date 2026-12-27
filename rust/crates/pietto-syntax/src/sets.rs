//! Token type sets (bit sets over the parser token types; EOF maps to bit 0).
use crate::tokens::*;

#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub struct TS(pub [u64; 3]);

#[inline]
pub const fn bit(t: u16) -> usize {
    if t == EOF { 0 } else { t as usize }
}

impl TS {
    pub const EMPTY: TS = TS([0; 3]);
    pub const fn of(list: &[u16]) -> TS {
        let mut s = [0u64; 3];
        let mut i = 0;
        while i < list.len() {
            let b = bit(list[i]);
            s[b / 64] |= 1 << (b % 64);
            i += 1;
        }
        TS(s)
    }
    pub const fn union(self, o: TS) -> TS {
        TS([self.0[0] | o.0[0], self.0[1] | o.0[1], self.0[2] | o.0[2]])
    }
    pub const fn minus(self, o: TS) -> TS {
        TS([
            self.0[0] & !o.0[0],
            self.0[1] & !o.0[1],
            self.0[2] & !o.0[2],
        ])
    }
    #[inline]
    pub fn has(&self, t: u16) -> bool {
        let b = bit(t);
        self.0[b / 64] >> (b % 64) & 1 == 1
    }
    pub fn add(&mut self, t: u16) {
        let b = bit(t);
        self.0[b / 64] |= 1 << (b % 64);
    }
    pub fn add_set(&mut self, o: TS) {
        *self = self.union(o);
    }
    pub fn is_empty(&self) -> bool {
        self.0 == [0; 3]
    }
    pub fn subset_of(&self, o: &TS) -> bool {
        self.minus(*o).is_empty()
    }
    /// Members in ascending token-type order (EOF, type -1, sorts first).
    pub fn members(&self) -> Vec<u16> {
        let mut v = Vec::new();
        for b in 0..192 {
            if self.0[b / 64] >> (b % 64) & 1 == 1 {
                v.push(if b == 0 { EOF } else { b as u16 });
            }
        }
        v
    }
}

pub const IDENT: TS = TS::of(&[
    IDENTIFIER,
    IMPORT,
    EXPORT,
    AS,
    ORDER,
    BY,
    ASC,
    DESC,
    PARTITION,
    ROWS,
    RANGE,
    GROUPS,
    CURRENT,
    ROW,
    UNBOUNDED,
    COLLECT,
    PRECEDING,
    FOLLOWING,
    EXCLUDE,
    NO,
    OTHERS,
    TIES,
    FIRST,
    LAST,
    RESPECT,
    IGNORE,
    NULLS,
    GROUP,
    LET,
    SATISFYING,
    HAVING,
    QUALIFY,
    RELATIONSHIP,
    ENDPOINT,
    INNER,
    LEFT,
    JOIN,
    VIA,
    CROSS,
    RIGHT,
    FULL,
    SEMI,
    ANTI,
    ASOF,
    UNION,
    INTERSECT,
    EXCEPT,
    ALL,
    DISTINCT,
    IF,
    ELSE,
    IN,
    CAST,
    VALUES,
    EXISTS,
    CAPTURE,
    SCALAR,
    DEF,
    RETURN,
    ANY,
    FOR,
]);
pub const SOFT: TS = TS::of(&[
    TYPE, ENUM, CONSTRAINT, DERIVE, SHAPE, CHECK, UNIQUE, ON, INDEX, WHEN, SOURCE, TABLE, FROM,
    WHERE, SELECT, QUERY, LIMIT, ENSURE, IS,
]);
pub const NAME: TS = IDENT.union(SOFT);
/// FIRST(groupingSets).
pub const GROUPING_SETS: TS = TS::of(&[ROLLUP, CUBE, GROUPING]);
/// FIRST(groupByItem).
pub const GROUP_KEY: TS = NAME.union(GROUPING_SETS).union(TS::of(&[NUMBER]));
pub const LITERALS: TS = TS::of(&[NUMBER, STRING, TRUE, FALSE, NULL, NONE]);
/// FIRST(primaryExpression) (also of qualifyPrimaryExpression).
pub const PRIMARY: TS = NAME.union(LITERALS).union(TS::of(&[LPAREN]));
/// FIRST(additiveExpression), errors.py _OPERAND_FIRST.
pub const OPERAND: TS = PRIMARY.union(TS::of(&[PLUS, MINUS]));
/// FIRST(expression), errors.py _EXPRESSION_FIRST.
pub const EXPR: TS = OPERAND.union(TS::of(&[NOT]));
pub const COMPARE_OPS: TS = TS::of(&[EQ, NE, LT, LE, GT, GE, LIKE]);
pub const JOIN_KINDS: TS = TS::of(&[INNER, LEFT, CROSS, RIGHT, FULL, SEMI, ANTI]);
pub const DECL_KINDS: TS = TS::of(&[
    TYPE,
    ENUM,
    SHAPE,
    SOURCE,
    TABLE,
    QUERY,
    DEF,
    RELATIONSHIP,
    CONSTANT,
    MODEL,
]);
pub const LAYOUT: TS = TS::of(&[EOF, NEWLINE, INDENT, DEDENT]);
/// FIRST(definition | relationshipDefinition | moduleStatement), errors.py _DECLARATION_FIRST.
pub const DECLARATION: TS = TS::of(&[
    TYPE,
    ENUM,
    CONSTRAINT,
    DERIVE,
    SHAPE,
    SOURCE,
    TABLE,
    QUERY,
    DEF,
    CHECK,
    RELATIONSHIP,
    IMPORT,
    FROM,
    EXPORT,
]);
pub const WINDOW_TAIL: TS = TS::of(&[FROM, RESPECT, IGNORE, WINDOW]);
