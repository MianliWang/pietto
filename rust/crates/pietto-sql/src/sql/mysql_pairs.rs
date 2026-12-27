//! Tests of two MySQL types, as MySQL 8.4 runs them:
//! - `=` that it answers from a key rounds the other value to the type of the key (1.5 to 2,
//!   23:59:59.5 to the next day) and may then drop the test. It needs no index of the user: it
//!   builds keys on the relations that it stores;
//! - a hash JOIN, for JOIN as for IN, NOT IN and EXISTS, compares two exact numbers in the most digits
//!   and the most places of the two and clamps a value that has more, with warning 1264 (25000000000
//!   to 9999999999.99);
//! - with the optimizer switch `batched_key_access`, a lookup in an index of a DECIMAL does the same
//!   where the two types have as many bytes before the decimal point: 99999999.99 finds the
//!   9999999.99 of a DECIMAL(9,2);
//! - beside a DOUBLE a key, a range and a folded constant miss rows, since two exact numbers may be
//!   one DOUBLE.
// server fault: rounded-index-key, clamped-hash-join-key, index-key-beside-a-double

#![deny(clippy::panic, clippy::unwrap_used, clippy::expect_used)]

/// What MySQL compares an operand as.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Operand {
    /// A column whose type the source does not state.
    Any,
    /// A Text, a Bytes or a UUID.
    Text,
    Int,
    /// Its digits and places, where they are known.
    Decimal(Option<(i64, i64)>),
    Double,
    Date,
    /// A DATETIME or a TIMESTAMP. Two that are known to have the same fractional digits need no
    /// `pair_test`.
    Timestamp,
}

/// How a test of two operands is written.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PairTest {
    /// As it stands.
    Plain,
    /// `bounded`: beside a key or a hash MySQL keeps every test but `=`.
    Bounds,
    /// `again`, for an operand of any type.
    Again,
    /// The test AND itself in DATETIME(6), for `!=` only the latter: MySQL would put a constant
    /// that one of the operands equals into two bounds.
    Stamps,
    /// The test with the exact number cast to DOUBLE.
    Double,
}

/// The form of a test in a statement whose warnings nobody reads. `operator` is `==` or `!=` for
/// each test that MySQL reads as one, such as IN of one option.
pub fn pair_test(operator: &str, left: Operand, right: Operand) -> PairTest {
    use Operand::{Any, Date, Decimal, Double, Int, Timestamp};
    let equality = matches!(operator, "==" | "!=");
    match (left, right) {
        (Double, Any | Int | Decimal(_)) | (Any | Int | Decimal(_), Double) => PairTest::Double,
        (Any, _) | (_, Any) if equality || operator == "same_value" => PairTest::Again,
        (Date | Timestamp, Timestamp) | (Timestamp, Date) if equality => PairTest::Stamps,
        // A column without places can be of an integer type, whose key rounds a value that has some.
        (Decimal(Some(left)), Decimal(Some(right)))
            if (left.1 == 0) == (right.1 == 0) && one_key_holds(left, right) =>
        {
            PairTest::Plain
        }
        (Int | Decimal(_), Decimal(_)) | (Decimal(_), Int)
            if equality || operator == "same_value" =>
        {
            PairTest::Bounds
        }
        _ => PairTest::Plain,
    }
}

/// Whether a number, written in all its digits, lies between -1 and 0. MySQL cuts one to the places
/// of the DECIMAL column beside it, -0.001 to 0, so that `<`, `<=`, `>` and `>=` read a 0 as that
/// number.
// server fault: number-cut-to-a-columns-places
pub fn is_cut_to_zero(number: &str) -> bool {
    number.starts_with("-0.") && number.bytes().any(|digit| matches!(digit, b'1'..=b'9'))
}

/// The digits of an operand, where they are known.
fn digits_of(operand: Operand) -> Option<(i64, i64)> {
    match operand {
        Operand::Int => Some((19, 0)),
        Operand::Decimal(digits) => digits,
        _ => None,
    }
}

/// The type to which MySQL converts each operand of an equality of two exact numbers, or of a BETWEEN
/// of three, in a statement that fails for a warning, as each of a project does: the hash of
/// `Bounds` still warns of a value that it clamps. An operand with the most places keeps its index
/// but where a lookup clamps. Past 65 digits the CAST itself clamps, to a value that this operand
/// cannot hold; None where it is a DECIMAL(65, s) and can.
pub fn quiet_casts(operands: &[Operand]) -> Option<Vec<Option<(i64, i64)>>> {
    let digits: Vec<(i64, i64)> =
        (operands.iter().map(|operand| digits_of(*operand))).collect::<Option<_>>()?;
    let most = |count: fn(&(i64, i64)) -> i64| digits.iter().map(count).max().unwrap_or(0);
    let (places, whole) = (most(|item| item.1), most(|item| item.0 - item.1));
    let int = |at: usize| operands[at] == Operand::Int;
    let pair_holds = |left, right| {
        if int(left) || int(right) {
            return places == 0;
        }
        one_key_holds(digits[left], digits[right])
    };
    let every = 0..operands.len();
    if (every.clone()).all(|left| (left + 1..operands.len()).all(|right| pair_holds(left, right))) {
        return Some(vec![None; operands.len()]);
    }
    if whole + places > 65 && digits.contains(&(65, places)) {
        return None;
    }
    let held = (whole + places).min(65);
    let cast = |at: usize| {
        let (precision, scale) = digits[at];
        let clamped = !int(at) && lookup_clamps(precision - scale, held - places);
        (scale < places || clamped).then_some((held, places))
    };
    Some(every.map(cast).collect())
}

/// Whether MySQL compares every value of two Decimals as it is.
fn one_key_holds((digits, places): (i64, i64), (others, other_places): (i64, i64)) -> bool {
    let (whole, other_whole) = (digits - places, others - other_places);
    whole.max(other_whole) + places.max(other_places) <= digits.max(others)
        && !lookup_clamps(whole, other_whole)
}

/// Whether two numbers of digits before the decimal point differ but fill as many bytes: MySQL
/// stores nine digits in four, and two of the rest in each byte.
fn lookup_clamps(whole: i64, other: i64) -> bool {
    let bytes = |digits: i64| digits / 9 * 4 + (digits % 9 + 1) / 2;
    whole != other && bytes(whole) == bytes(other)
}

/// The test `test` of `left` and `right` in the form of `PairTest::Bounds`.
pub fn bounded(operator: &str, test: &str, left: &str, right: &str) -> String {
    match operator {
        "!=" => format!("{left} < {right} OR {left} > {right}"),
        // Of two NULL values the bounds are NULL.
        "same_value" => {
            format!("{test} AND COALESCE({left} <= {right} AND {left} >= {right}, TRUE)")
        }
        _ => format!("{test} AND {left} <= {right} AND {left} >= {right}"),
    }
}

/// A test as the argument of a function. COALESCE hides from MySQL that the test is NULL without the
/// row of an outer JOIN, which a sum does not.
pub fn argument(test: &str, has_outer_join: bool) -> String {
    if has_outer_join {
        format!("(({test}) + 0)")
    } else {
        format!("COALESCE({test})")
    }
}

/// The test `test` in the form of `PairTest::Again`: MySQL answers a test from a key only where it
/// stands alone or under AND, OR and NOT, and computes an argument as it is written. `first` holds
/// where `test` does.
pub fn again(operator: &str, first: &str, test: &str, has_outer_join: bool) -> String {
    let argument = argument(test, has_outer_join);
    match operator {
        "!=" => argument,
        _ => format!("{first} AND {argument}"),
    }
}

/// The first test of `again` for an `Any`, the side at `any`, beside a value that is no constant, whose
/// sides `write` places in it. MySQL looks a value up in the type of the key, and so finds no row of
/// an Int by a DATE, or of a DECIMAL by a text. So one side alone is a column that has a key: the
/// `Any`, whose rows a value of a stated type finds in the form of `looked_up_by`, or the text beside
/// it. Of two sides of any type neither is. A JOIN hashes by each of these tests.
///
/// Where a statement `reads_in_order`, a lookup by a number can find one of the two zeros of a DOUBLE,
/// so there the sums are compared.
pub fn keyless(
    sides: [&str; 2],
    any: usize,
    beside: Operand,
    in_order: bool,
    write: impl Fn(&[String]) -> String,
) -> String {
    let (key, value) = (sides[any], sides[1 - any]);
    let (coalesced, sum) = (format!("COALESCE({key})"), format!("({value} + 0)"));
    let mut written = match beside {
        Operand::Int | Operand::Decimal(_) if in_order => [format!("({key} + 0)"), sum],
        Operand::Int | Operand::Decimal(_) => [key.to_owned(), sum],
        Operand::Date => [key.to_owned(), format!("CAST({value} AS DATE)")],
        Operand::Timestamp => [key.to_owned(), format!("CAST({value} AS DATETIME(6))")],
        Operand::Text => [coalesced, value.to_owned()],
        Operand::Any | Operand::Double => [coalesced, format!("COALESCE({value})")],
    };
    written.rotate_left(any);
    write(&written)
}

/// A condition that each row of `column`, of a stated type, meets that equals the `Any` of the SQL `any`,
/// and by which MySQL finds these rows in a key of the column. Beside `or` it hashes no row, and
/// `keyless` serves the key of the other side alone. A DOUBLE equals several exact numbers where its next
/// value is further away than theirs, so there they lie between two bounds. No number of a DECIMAL has more than
/// 65 digits; the margin of a larger DOUBLE would pass the type. The margin is computed as a DOUBLE, since
/// the least BIGINT has no ABS of its type. The `<=>` of `same_value` finds the NULLs: by `IS NULL` for both
/// sides MySQL reads the whole table in an outer JOIN.
pub fn by_own_key(operator: &str, stated: Operand, column: &str, any: &str) -> Option<String> {
    let margin = format!("LEAST(ABS({any} + 0e0), 1e65) * 1e-15");
    let own = match stated {
        Operand::Int | Operand::Decimal(_) => {
            format!("{column} >= ({any} + 0) - {margin} AND {column} <= ({any} + 0) + {margin}")
        }
        Operand::Date | Operand::Timestamp if operator == "same_value" => {
            return Some(format!("{column} <=> COALESCE({any})"));
        }
        Operand::Date | Operand::Timestamp => return Some(format!("{column} = COALESCE({any})")),
        Operand::Text | Operand::Any | Operand::Double => return None,
    };
    Some(match operator {
        "same_value" => format!("({own} OR {column} <=> ({any} + 0))"),
        _ => own,
    })
}

/// The SQL of a value by which MySQL looks a column of `rows` up, where the two have these types and
/// this SQL, and each condition on the value under which that may miss a row. It does so in a subquery
/// that it runs once for each row outside, where it has no hash:
/// - a computed time has the type of a text to a key without the CAST;
/// - a DOUBLE or a text finds one exact number, though it can equal several where its next value is
///   further away than theirs. An exact number is another one with a tenth of a step added;
/// - no conversion of a value finds each row of a column of another kind, such as a text in the key
///   of a DECIMAL. Both kinds are known when the SQL runs. A JSON column holds several, and no key;
/// - a lookup in the order of a key finds one of the two zeros of a DOUBLE (`mysql_zeros`). The name of
///   that kind is a value of JSON_TYPE too, since MySQL refuses to compare one with a literal.
pub fn looked_up_by(
    types: [Operand; 2],
    [column, sql]: [&str; 2],
    rows: &str,
    ordered: bool,
) -> Option<(String, Vec<String>)> {
    use Operand::{Any, Date, Decimal, Int, Text, Timestamp};
    let kind = |sql: &str| format!("JSON_TYPE(JSON_EXTRACT(JSON_ARRAY({sql}), '$[0]'))");
    let stored = format!(
        "(SELECT {} FROM {rows} WHERE {column} IS NOT NULL LIMIT 1)",
        kind(column)
    );
    let number = format!("({sql} + 0)");
    let mut misses = Vec::new();
    let value = match types {
        [Any, Int | Decimal(_) | Any | Text] | [Date | Timestamp | Text, Any] => sql.to_owned(),
        [Any, Date] => format!("CAST({sql} AS DATE)"),
        [Any, Timestamp] => format!("CAST({sql} AS DATETIME(6))"),
        [Int | Decimal(_), Any] => {
            let places = match types[0] {
                Decimal(digits) => digits.map_or(29, |(_, places)| places.clamp(0, 29)),
                _ => 0,
            };
            let step = "0".repeat(places as usize);
            misses.push(format!("{number} + 0.{step}1 = {number}"));
            number.clone()
        }
        _ => return None,
    };
    if matches!(types, [Any, Any | Text]) {
        let kind = kind(sql);
        misses.push(format!("({sql} IS NOT NULL AND {kind} <> {stored})"));
    }
    if ordered && matches!(types, [Any, Int | Decimal(_) | Any | Text]) {
        misses.push(format!("({number} = 0 AND {stored} = JSON_TYPE('0.0'))"));
    }
    Some((value, misses))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_test_has_the_form_that_its_two_types_need() {
        let decimal = |precision, scale| Operand::Decimal(Some((precision, scale)));
        let int = Operand::Int;
        let (kept, bounds) = (PairTest::Plain, PairTest::Bounds);
        let plain = Some([None, None]);
        let left = |precision, scale| Some([Some((precision, scale)), None]);
        let right = |precision, scale| Some([None, Some((precision, scale))]);
        let both = |precision, scale| Some([Some((precision, scale)); 2]);
        let table = [
            // MySQL compares in DECIMAL(12,2), which does not hold 12 digits.
            (decimal(12, 0), decimal(12, 2), bounds, left(14, 2)),
            (decimal(12, 2), decimal(12, 0), bounds, right(14, 2)),
            (decimal(12, 2), decimal(10, 4), bounds, left(14, 4)),
            // MySQL's type holds both.
            (decimal(12, 2), decimal(12, 2), kept, plain),
            (decimal(12, 2), decimal(10, 2), kept, plain),
            (int, int, kept, plain),
            // 7, 8 and 9 digits fill four bytes.
            (decimal(9, 2), decimal(11, 2), bounds, left(11, 2)),
            (decimal(9, 2), decimal(8, 0), bounds, both(10, 2)),
            (decimal(12, 3), decimal(7, 0), bounds, right(12, 3)),
            // An integer key rounds 1.5 whatever the digits.
            (int, decimal(12, 2), bounds, left(21, 2)),
            (decimal(30, 2), int, bounds, right(30, 2)),
            (int, decimal(25, 0), bounds, plain),
            (int, decimal(20, 0), bounds, plain),
            (decimal(10, 0), decimal(12, 2), bounds, plain),
            // No DECIMAL holds both: 38 and 30 digits.
            (decimal(38, 0), decimal(38, 30), bounds, left(65, 30)),
            (decimal(38, 0), decimal(64, 30), bounds, both(65, 30)),
            (decimal(35, 0), decimal(65, 30), bounds, plain),
            (decimal(36, 0), decimal(65, 30), bounds, None),
        ];
        for (left, right, read_by_nobody, quiet) in table {
            assert_eq!(
                (
                    pair_test("==", left, right),
                    pair_test("<", left, right),
                    quiet_casts(&[left, right])
                ),
                (
                    read_by_nobody,
                    PairTest::Plain,
                    quiet.map(|casts| casts.to_vec())
                ),
                "{left:?} = {right:?}"
            );
        }
        let computed = Operand::Decimal(None);
        assert_eq!(pair_test("==", int, computed), PairTest::Bounds);
        let chain = [decimal(12, 2), int, decimal(10, 4)];
        let cast = Some((23, 4));
        assert_eq!(quiet_casts(&chain), Some(vec![cast, cast, None]));
    }

    #[test]
    fn the_bounds_say_what_the_test_says() {
        let written = |operator: &str, test: &str| bounded(operator, test, "a", "b");
        assert_eq!(written("==", "a IN (b)"), "a IN (b) AND a <= b AND a >= b");
        assert_eq!(written("!=", "a <> b"), "a < b OR a > b");
        assert_eq!(
            written("same_value", "a <=> b"),
            "a <=> b AND COALESCE(a <= b AND a >= b, TRUE)"
        );
    }

    #[test]
    fn one_side_beside_an_any_is_a_column_of_a_key() {
        let test = |sides: &[String]| format!("{} = {}", sides[0], sides[1]);
        let written = |beside, any| keyless(["a", "b"], any, beside, false, test);
        assert_eq!(written(Operand::Int, 0), "a = (b + 0)");
        assert_eq!(written(Operand::Decimal(None), 1), "(a + 0) = b");
        assert_eq!(written(Operand::Date, 0), "a = CAST(b AS DATE)");
        assert_eq!(written(Operand::Timestamp, 1), "CAST(a AS DATETIME(6)) = b");
        assert_eq!(written(Operand::Text, 1), "a = COALESCE(b)");
        // Two columns of any type can differ in every way.
        assert_eq!(written(Operand::Any, 0), "COALESCE(a) = COALESCE(b)");
        let in_order = keyless(["a", "b"], 0, Operand::Int, true, test);
        assert_eq!(in_order, "(a + 0) = (b + 0)");
        assert_eq!(again("==", "a", "b", false), "a AND COALESCE(b)");
        assert_eq!(again("==", "a", "b", true), "a AND ((b) + 0)");
        assert_eq!(again("!=", "a", "b", false), "COALESCE(b)");
    }

    #[test]
    fn a_lookup_names_when_it_may_miss_a_row() {
        let any = Operand::Any;
        let looked_up = |key, value| looked_up_by([key, value], ["z.k", "x"], "u AS z", false);
        let exact = |sql: &str| Some((sql.to_owned(), Vec::new()));
        assert_eq!(looked_up(any, Operand::Int), exact("x"));
        assert_eq!(looked_up(Operand::Text, any), exact("x"));
        assert_eq!(looked_up(any, Operand::Date), exact("CAST(x AS DATE)"));
        assert_eq!(looked_up(Operand::Int, Operand::Int), None);
        let miss = |key, value| looked_up(key, value).map_or_else(Vec::new, |(_, misses)| misses);
        assert_eq!(miss(Operand::Int, any), ["(x + 0) + 0.1 = (x + 0)"]);
        assert_eq!(
            miss(Operand::Decimal(Some((12, 2))), any),
            ["(x + 0) + 0.001 = (x + 0)"]
        );
        let stored = "(SELECT JSON_TYPE(JSON_EXTRACT(JSON_ARRAY(z.k), '$[0]')) FROM u AS z WHERE z.k IS \
                      NOT NULL LIMIT 1)";
        assert_eq!(
            miss(any, any),
            [format!(
                "(x IS NOT NULL AND JSON_TYPE(JSON_EXTRACT(JSON_ARRAY(x), '$[0]')) <> {stored})"
            )]
        );
        let ordered = looked_up_by([any, Operand::Int], ["z.k", "x"], "u AS z", true);
        assert_eq!(
            ordered.map(|(_, misses)| misses),
            Some(vec![format!(
                "((x + 0) = 0 AND {stored} = JSON_TYPE('0.0'))"
            )])
        );
        assert_eq!(miss(any, Operand::Text), miss(any, any));
    }
}
