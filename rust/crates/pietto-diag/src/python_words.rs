//! The words of Python, its libraries and SQL that Pietto says in another way, each with the way.
//!
//! [`WORDS`] is the one table. The parser reads it through [`syntax_way`] and [`brace_way`], the
//! function resolver and the operators through [`way`]. A word that Pietto takes itself leaves it.
//! `tests/test_semantic_python_words.py` writes each word and compiles the way that its message
//! names; a way that a target does not take says so in its text.

#![deny(clippy::panic, clippy::unwrap_used, clippy::expect_used)]

use std::collections::HashMap;

use crate::errors::{EXPRESSION_WORDS, Token, is_layout};
use crate::generated::pietto_parser as p;

/// How a person writes a word.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    /// `word(x)` and `module.word(x)`, and `x.word()` where no [`Kind::Method`] row fits.
    Call,
    /// `x.word()`, whose word alone is a function of Pietto.
    Method,
    /// An operator, a literal or a named argument inside an expression.
    Operator,
    /// A word that starts a line.
    Statement,
}

/// One row of [`WORDS`].
#[derive(Debug, Clone, Copy)]
pub struct Word {
    pub words: &'static [&'static str],
    pub kind: Kind,
    /// The types of the first operand that the way is for; none stands for each.
    pub of: &'static [&'static str],
    /// The number of operands that the way is for, the `x` of `x.word()` among them.
    pub operands: Option<usize>,
    /// The way. `{0}` is the first operand as it was written, or `x`, `{1}` the second, or `y`;
    /// `{1|5}` has an example of its own where there is no operand, and `...` stands for one that a
    /// message does not repeat. `{key}` is a unique key of the rows, in which an order ends. A text that starts with ``write `CALL` `` gives the value that the
    /// word gives, but for what it says after it, so an editor may write CALL; [`way`] says which
    /// operands CALL has no place for.
    pub text: &'static str,
}

const fn call(words: &'static [&'static str], text: &'static str) -> Word {
    row(Kind::Call, words, &[], None, text)
}

const fn method(
    words: &'static [&'static str],
    operands: Option<usize>,
    text: &'static str,
) -> Word {
    row(Kind::Method, words, &[], operands, text)
}

const fn takes(words: &'static [&'static str], operands: usize, text: &'static str) -> Word {
    row(Kind::Call, words, &[], Some(operands), text)
}

const fn of(
    words: &'static [&'static str],
    of: &'static [&'static str],
    text: &'static str,
) -> Word {
    row(Kind::Call, words, of, None, text)
}

const fn operator(words: &'static [&'static str], text: &'static str) -> Word {
    row(Kind::Operator, words, &[], None, text)
}

const fn statement(words: &'static [&'static str], text: &'static str) -> Word {
    row(Kind::Statement, words, &[], None, text)
}

const fn row(
    kind: Kind,
    words: &'static [&'static str],
    of: &'static [&'static str],
    operands: Option<usize>,
    text: &'static str,
) -> Word {
    Word {
        words,
        kind,
        of,
        operands,
        text,
    }
}

const NUMBERS: &[&str] = &["Int", "Float", "Decimal"];

/// The types whose values are neither true nor false in SQL's `IS TRUE`; `enum` stands for each one
/// of the file.
const NO_TRUTH: &[&str] = &[
    "enum",
    "Text",
    "Date",
    "Timestamp",
    "Instant",
    "Duration",
    "UUID",
    "Json",
    "Bytes",
];

const NO_NAMES: &str = "Pietto has no names of months and days: join a table of them on \
                        `month({0})` or `weekday({0})`";

const PARTS_AS_TEXT: &str = "Pietto writes no time by a format: \
                             `concat(Text(year({0})), \"-\", lpad(Text(month({0})), 2, \"0\"))` \
                             (not on SQLite) is its year and month as a Text, and \
                             `date_trunc(\"month\", {0})` their value";

/// The conversions that stand in for `CAST` and `x::type`.
pub const CAST: &str = "Pietto has no cast: `Float(n)` and `Decimal(n, p, s)` convert a number, \
                        `Text(n)` writes an Int as Text, and `date_of(ts)` gives a Timestamp's Date";

const MEAN_OF_TESTS: &str = "write `avg(1 if {0} else 0)`, where None counts as False";

/// The first row that fits is the way.
pub const WORDS: &[Word] = &[
    // Text.
    takes(
        &["strip"],
        1,
        "write `trim({0})`, which takes the spaces from both ends",
    ),
    call(
        &["strip"],
        "`trim({0})` takes the spaces from both ends; no function takes other characters",
    ),
    call(
        &["lstrip", "rstrip"],
        "`trim({0})` takes the spaces from both ends; no function takes characters from one end",
    ),
    call(&["casefold"], "write `lower({0})`, which keeps a `ß`"),
    call(
        &["capitalize"],
        "write `concat(upper(substr({0}, 1, 1)), lower(substr({0}, 2, 1000000)))`",
    ),
    call(
        &["title", "swapcase"],
        "Pietto changes the case of a whole text, with `upper({0})` or `lower({0})`",
    ),
    call(
        &["center", "ljust"],
        "Pietto fills a text on its left only, with `lpad({0}, {1|9}, {2|\" \"})`",
    ),
    call(
        &["reversed"],
        "no function turns a text round; `order by {key desc}` turns rows round",
    ),
    call(
        &["expandtabs"],
        "`replace({0}, \"\\t\", \"    \")` writes four spaces for each tab; Python fills to the next \
         multiple of its tab size, 8 where none is given",
    ),
    call(
        &["removeprefix"],
        "write `substr({0}, {2|3}, 1000000) if starts_with({0}, {1|\"a-\"}) else {0}`",
    ),
    call(&["startswith"], "write `starts_with({0}, {1|\"a\"})`"),
    call(&["endswith"], "write `ends_with({0}, {1|\"a\"})`"),
    call(
        &["zfill"],
        "write `lpad({0}, {1|5}, \"0\")`, for a text without a sign",
    ),
    call(
        &["pad to field"],
        "write `lpad({0}, {1}, {2|\" \"})` (not on MySQL, DuckDB and SQLite, which take a number as \
         the width)",
    ),
    call(
        &["rjust"],
        "write `lpad({0}, {1|5}, {2|\" \"})`, which pads like Python `str.rjust` and never truncates",
    ),
    call(
        &["isdigit", "isdecimal", "isnumeric"],
        "write `matches({0}, \"^[0-9]+$\")` (not on SQLite)",
    ),
    call(
        &["isalnum"],
        "write `matches({0}, \"^[A-Za-z0-9]+$\")` (not on SQLite), for letters of ASCII",
    ),
    call(
        &["isalpha"],
        "write `matches({0}, \"^[A-Za-z]+$\")` (not on SQLite), for letters of ASCII",
    ),
    method(
        &["count"],
        Some(1),
        "`count()` counts the rows, and `count({0})` the values that are not None",
    ),
    call(
        &["count pattern"],
        "no function counts the matches of a pattern; `len({0}) - len(replace({0}, \"a\", \"\"))` \
         counts one character",
    ),
    method(
        &["count"],
        None,
        "write `len({0}) - len(replace({0}, {1|\"a\"}, \"\"))` for one character",
    ),
    call(
        &["translate"],
        "write one `replace({0}, \"a\", \"x\")` for each character",
    ),
    call(
        &["join"],
        "write `string_agg({1|x}, {0|\",\"}, order by {key})` for the rows of a group (not on MySQL), \
         `concat(x, {0|\",\"}, y)` for the fields of a row",
    ),
    call(
        &["re.search"],
        "write `matches({1}, {0|\"a\"})` (not on SQLite); a pattern is an ordinary text",
    ),
    call(
        &["re.match"],
        "a match at the start is `matches({1}, \"^([a-z]+)\")` (not on SQLite), with `^(` and `)` \
         around the pattern",
    ),
    call(
        &["re.fullmatch"],
        "a match of the whole text is `matches({1}, \"^([a-z]+)$\")` (not on SQLite), with `^(` \
         and `)$` around the pattern",
    ),
    call(
        &["str.contains"],
        "write `matches({0}, {1|\"a\"})` (not on SQLite), as pandas reads a pattern there",
    ),
    call(
        &["regexp_like", "regexp_matches"],
        "write `matches({0}, {1|\"a\"})` (not on SQLite)",
    ),
    call(
        &[
            "regexp_replace",
            "regexp_substr",
            "regexp_extract",
            "re.sub",
            "re.findall",
            "re.split",
        ],
        "no function takes or replaces a part by a pattern; `matches(x, \"a\")` tests one (not on \
         SQLite)",
    ),
    call(&["length", "char_length"], "use `len(Text)` instead"),
    call(&["concat"], "write `concat(...)` in lowercase"),
    call(
        &["mid"],
        "write `substr(s, start, count)`, which counts from 1",
    ),
    call(&["btrim"], "write `trim(s)`, which trims both ends"),
    // Numbers and conversions.
    of(&["bool"], NUMBERS, "write the test, `{0} != 0`"),
    of(&["bool"], &["Text"], "write the test, `{0} != \"\"`"),
    call(
        &["bool"],
        "write the test, such as `n != 0`, or `t != \"\"` for a text",
    ),
    of(
        &["float"],
        &["Text"],
        "no function reads a number from a Text",
    ),
    of(&["float"], &["Float"], "`{0}` is a Float already"),
    of(
        &["float"],
        &["Bool"],
        "write `Float(1 if {0} else 0)`, where None counts as False",
    ),
    of(&["float"], &["Int", "Decimal", ""], "write `Float({0})`"),
    call(&["float"], "`Float(n)` takes an Int or a Decimal only"),
    of(
        &["int"],
        &["Decimal"],
        "write `round({0}, 0, \"toward_zero\")`; the result stays a Decimal",
    ),
    of(
        &["int"],
        &["Bool"],
        "write `1 if {0} else 0`, where None counts as False",
    ),
    call(
        &["int"],
        "no conversion to Int exists; `Float(n)` and `Text(n)` convert an Int",
    ),
    of(&["str"], &["Int"], "write `Text({0})`"),
    of(&["str"], &["Text"], "`{0}` is a Text already"),
    of(
        &["str"],
        &["Bool"],
        "write `\"True\" if {0} else \"False\"`, where None counts as False",
    ),
    of(
        &["str", "isoformat"],
        &["Date"],
        "write `concat(Text(year({0})), \"-\", lpad(Text(month({0})), 2, \"0\"), \"-\", \
         lpad(Text(day({0})), 2, \"0\"))` (not on SQLite)",
    ),
    of(&["str"], &["Timestamp"], PARTS_AS_TEXT),
    call(
        &["str"],
        "`Text(n)` writes an Int only; select another value and let your program write it",
    ),
    call(&["isoformat"], PARTS_AS_TEXT),
    of(
        &["astype"],
        &["Int"],
        "a Float of it is `Float({0})`, and `Text({0})` writes it as a Text",
    ),
    of(&["astype"], &["Decimal"], "a Float of it is `Float({0})`"),
    call(
        &["astype"],
        "`Float(n)` takes an Int or a Decimal, and `Text(n)` an Int",
    ),
    call(&["cast"], CAST),
    takes(&["pow"], 3, "Pietto has no function for a modular power"),
    call(&["pow product"], "a power is a product: write `{0}`"),
    call(
        &["pow", "math.pow"],
        "a small whole power is a product: the square of {0} is `{0} * {0}`; no function gives \
         another power",
    ),
    call(
        &["divmod"],
        "write two fields, `{0} / {1|3}` and `{0} % {1|3}`, for numbers that are not negative",
    ),
    call(
        &["comb"],
        "the pairs that {0} rows make are `{0} * ({0} - 1) / 2`",
    ),
    call(
        &["bit_count", "gcd", "factorial", "linear_regression"],
        "Pietto has no bit counts, gcd, factorial or regression",
    ),
    call(
        &["isclose"],
        "write `abs({0} - {1|0.1}) <= 0.000000001`, with the difference that you allow",
    ),
    of(&["is_integer"], &["Int"], "`{0}` is an Int already"),
    of(&["is_integer"], &["Decimal"], "write `{0} == round({0})`"),
    call(&["is_integer"], "write `{0} == round({0})` (not on SQLite)"),
    call(
        &["quantize"],
        "`round({0}, 1, \"half_even\")` keeps one digit after the point",
    ),
    takes(
        &["floor"],
        1,
        "write `round(x, 0, \"floor\")` for a Decimal, and `round(x) if round(x) <= x else \
         round(x) - 1.0` for a Float (not on SQLite)",
    ),
    call(
        &["ceil", "ceiling"],
        "write `round(x, 0, \"ceiling\")` for a Decimal, and `round(x) if round(x) >= x else \
         round(x) + 1.0` for a Float (not on SQLite)",
    ),
    row(
        Kind::Call,
        &["trunc", "truncate"],
        &["Decimal"],
        Some(2),
        "write `round({0}, {1}, \"toward_zero\")`",
    ),
    call(
        &["trunc", "truncate"],
        "write `round(x, 0, \"toward_zero\")` for a Decimal, or `date_trunc(unit, x)` for a Date \
         or Timestamp",
    ),
    takes(&["clip"], 3, "write `min(max({0}, {1|0}), {2|5})`"),
    takes(
        &["clip"],
        2,
        "write `max({0}, {1})`, with the lower bound alone",
    ),
    call(
        &["clip upper"],
        "write `min({0}, {1})`, with the upper bound alone",
    ),
    call(&["clip"], "a value from 0 to 5 is `min(max({0}, 0), 5)`"),
    call(
        &["greatest"],
        "write `max(a, b)`, which is None when either value is None",
    ),
    call(
        &["least"],
        "write `min(a, b)`, which is None when either value is None",
    ),
    // None and choices.
    takes(
        &["fillna", "ifnull", "isnull", "nvl"],
        2,
        "write `coalesce({0}, {1|0})`",
    ),
    call(&["fillna"], "a value for None is `coalesce({0}, 0)`"),
    call(&["not"], "keywords are lowercase: write `not`"),
    call(&["isna", "isnull"], "write `{0} is None`"),
    call(&["notna", "notnull"], "write `{0} is not None`"),
    takes(
        &["np.where", "where", "iif"],
        3,
        "write `{1|1} if {0|x > 5} else {2|0}`; every `if` has its `else`",
    ),
    call(
        &["np.where", "where", "when", "iif"],
        "write `1 if x > 5 else 0`; every `if` has its `else`",
    ),
    call(
        &["cut"],
        "each range has its name in a choice, such as \
         `\"low\" if {0} <= 3 else \"mid\" if {0} <= 7 else \"high\"`, where None is \"high\" too",
    ),
    call(
        &["isin"],
        "write the values in parentheses, `{0} in (\"a\", \"b\")`",
    ),
    // Groups.
    of(&["mean", "fmean"], &["Bool"], MEAN_OF_TESTS),
    call(&["mean", "fmean"], "write `avg({0})`"),
    call(
        &["counter", "value_counts"],
        "one row for each value is `group by {0}` with `count()`",
    ),
    call(&["size"], "write `count()`"),
    call(
        &["mode", "multimode"],
        "the most frequent value is the first row of `group by {0}` with `n = count()`, \
         `order by n desc, {0}` and `limit 1`",
    ),
    call(
        &["nlargest"],
        "the largest are the first rows of `order by {0} desc, {key}`; \
         `row_number() window(order by {0} desc, {key})` numbers them, with a `partition by` in each group",
    ),
    call(
        &["corr", "correlation"],
        "Pietto has no correlation yet; it can be built from `sum({0} * {1})`, `sum({0})`, \
         `sum({1})` and `count()`",
    ),
    call(
        &["array_agg", "collect", "list"],
        "a Collect read is the select item `name = collect relation` in an EXPLICIT_MODULES project",
    ),
    call(
        &["group_concat"],
        "write `string_agg({0}, {1|\",\"}, order by {key})` (not on MySQL)",
    ),
    call(
        &["stdev", "stddev_samp", "statistics.stdev"],
        "write `stddev({0})` (not on SQLite), the sample standard deviation (Python \
         `statistics.stdev`)",
    ),
    call(
        &["statistics.variance", "var_samp"],
        "write `variance({0})` (not on SQLite), the sample variance (Python `statistics.variance`)",
    ),
    call(
        &["var"],
        "pandas `var()` is the sample variance: write `variance({0})` (not on SQLite); numpy `var` is \
         the population variance: write `pvariance({0})` (not on SQLite)",
    ),
    call(
        &["variance"],
        "write lowercase `variance({0})` (not on SQLite) for the sample variance (PostgreSQL \
         `VARIANCE`, pandas `var()`); MySQL `VARIANCE` and numpy `var` are the population variance: \
         write `pvariance({0})` (not on SQLite)",
    ),
    call(
        &["std"],
        "pandas `std()` is the sample deviation: write `stddev({0})` (not on SQLite); numpy `std` and \
         MySQL `STD` are the population deviation: write `pstdev({0})` (not on SQLite)",
    ),
    call(
        &["stddev"],
        "write lowercase `stddev({0})` (not on SQLite) for the sample deviation (PostgreSQL `STDDEV`, \
         pandas `std()`); MySQL `STDDEV` and numpy `std` are the population deviation: write \
         `pstdev({0})` (not on SQLite)",
    ),
    call(
        &["var_pop", "statistics.pvariance"],
        "write `pvariance({0})` (not on SQLite), the population variance (Python \
         `statistics.pvariance`)",
    ),
    call(
        &["stddev_pop", "pstddev", "statistics.pstdev"],
        "write `pstdev({0})` (not on SQLite), the population standard deviation (Python \
         `statistics.pstdev`)",
    ),
    call(
        &["pvariance"],
        "write lowercase `pvariance({0})` (not on SQLite)",
    ),
    call(&["pstdev"], "write lowercase `pstdev({0})` (not on SQLite)"),
    call(
        &["count_if", "countif"],
        "write `sum(1 if {0|x > 5} else 0)`",
    ),
    call(
        &["count_if for"],
        "write `sum(1 for o in group if ...)` or `sum(o.v for o in group if ...)`",
    ),
    call(&["sum_if", "sumif"], "write `sum({0} if {1|x > 5} else 0)`"),
    call(
        &["nunique", "n_unique"],
        "`count_distinct({0})` does not count None (polars `n_unique` counts null as a \
         value; pandas `nunique()` skips it by default); for several columns \
         `count_distinct(a, b)` (not on SQLite)",
    ),
    call(
        &["set"],
        "write `count_distinct(a, b)` (not on SQLite) for the number of distinct combinations of \
         several columns, `count_distinct(x)` for one",
    ),
    call(
        &["any_value", "nth", "head"],
        "Pietto never picks an arbitrary row; write `first({0}, order by {key})` (not on MySQL)",
    ),
    takes(
        &["arg_max", "argmax", "max_by", "idxmax"],
        2,
        "write `first({0}, order by {1} desc, {key})` (not on MySQL)",
    ),
    call(
        &["arg_max", "argmax", "max_by", "idxmax"],
        "the row with the largest {0} gives its `x` with `first(x, order by {0} desc, {key})` (not on \
         MySQL); numpy and polars `argmax` return a position, not a value",
    ),
    takes(
        &["arg_min", "argmin", "min_by", "idxmin"],
        2,
        "write `first({0}, order by {1}, {key})` (not on MySQL)",
    ),
    call(
        &["arg_min", "argmin", "min_by", "idxmin"],
        "the row with the smallest {0} gives its `x` with `first(x, order by {0}, {key})` (not on \
         MySQL)",
    ),
    call(
        &[
            "percentile",
            "percentile_approx",
            "percentile_cont",
            "approx_percentile",
        ],
        "write `quantile(x, q)`, the interpolated quantile (pandas `Series.quantile`) with q a \
         Float literal from 0.0 to 1.0; `median(x)` is `quantile(x, 0.5)`",
    ),
    call(
        &["percentile_disc"],
        "write `quantile(x, q)`, the interpolated quantile (pandas `Series.quantile`) with q a \
         Float literal from 0.0 to 1.0; a discrete percentile that picks one value is not \
         available",
    ),
    method(
        &["first"],
        None,
        "the rows of a group have no order: write `first({0}, order by {key})` (not on MySQL)",
    ),
    method(
        &["last"],
        None,
        "the rows of a group have no order: write `last({0}, order by {key})` (not on MySQL)",
    ),
    // Rows in an order.
    method(&["rank"], None, "write `rank() window(order by {0})`"),
    call(
        &["enumerate", "zip", "sorted"],
        "rows have no position: `row_number() window(order by {key})` numbers them, `order by` sorts \
         them",
    ),
    call(
        &["accumulate", "cumsum"],
        "a running total is `sum({0}) window(order by {key})`",
    ),
    call(
        &["diff"],
        "write `{0} - {2|lag}({0}, {1|1}) window(order by {key})`",
    ),
    of(
        &["pct_change"],
        &["Int"],
        "write `Float({0}) / {2|lag}({0}, {1|1}) window(order by {key}) - 1.0`",
    ),
    call(
        &["pct_change"],
        "write `{0} / {2|lag}({0}, {1|1}) window(order by {key}) - 1`",
    ),
    call(
        &["shift"],
        "write `{2|lag}({0}, {1|1}) window(order by {key})`; `lag` reads a row before, `lead` a later \
         one",
    ),
    call(
        &["ffill", "bfill", "interpolate"],
        "Pietto fills no gap from other rows; `lag({0}) window(order by {key})` reads one row back",
    ),
    call(
        &["rolling mean"],
        "write `avg({0}) window(order by {key} rows between {1|2} preceding and current row)` (not on \
         SQLite), over fewer rows at the start",
    ),
    call(
        &["rolling sum"],
        "write `sum({0}) window(order by {key} rows between {1|2} preceding and current row)`, over \
         fewer rows at the start; SQLite takes no such sum of a Float",
    ),
    of(
        &["rolling"],
        &["Float"],
        "write `sum({0}) window(order by {key} rows between {1|2} preceding and current row)` (not on \
         SQLite), over fewer rows at the start",
    ),
    call(
        &["rolling"],
        "write `{2|sum}({0}) window(order by {key} rows between {1|2} preceding and current row)`, \
         over fewer rows at the start",
    ),
    call(
        &["rolling other"],
        "a window takes `sum`, `count`, `avg`, `min` and `max`: `max({0}) window(order by {key} rows \
         between {1|2} preceding and current row)`; no function gives another value of the last rows",
    ),
    call(&["over"], "write `{0|sum(x)} window(partition by {1|grp})`"),
    call(
        &["qcut", "quantiles"],
        "number the parts with `ntile({1|4}) window(order by {0}, {key})`",
    ),
    call(
        &["generate_series"],
        "it is a table function, read with `from generate_series(start, stop, step) as n` in an \
         EXPLICIT_MODULES project",
    ),
    call(
        &["unnest"],
        "an Unnest is `let o = unnest(binding.field)` that a later JOIN of the same body reads, in \
         an EXPLICIT_MODULES project",
    ),
    // Times.
    of(
        &["date"],
        &["Text"],
        "no function reads a day from a Text; a written day is a text beside the field, \
         `day >= \"2024-01-01\"`",
    ),
    call(
        &["Instant calendar"],
        "an Instant has no calendar; choose a zone first, such as `local({0}, \"UTC\")`",
    ),
    of(&["date"], &["Date"], "`{0}` is a Date already"),
    takes(&["date"], 1, "write `date_of({0})`"),
    call(
        &["date"],
        "a written day is a text beside the field, `day >= \"2024-01-01\"`",
    ),
    call(
        &["datetime"],
        "a written time is a text beside the field, `ts >= \"2024-01-01 00:00:00\"`",
    ),
    call(
        &["combine"],
        "no function joins a Date and a time: keep the Timestamp, whose day is `date_of({1|ts})`",
    ),
    takes(
        &["time"],
        1,
        "write `hour({0}) * 60 + minute({0})`, the minutes of the day",
    ),
    call(&["strftime name", "month_name", "day_name"], NO_NAMES),
    call(&["strftime"], PARTS_AS_TEXT),
    method(&["weekday"], None, "write `weekday({0})`, 0 for Monday"),
    call(&["isoweekday"], "write `weekday({0}) + 1`"),
    call(
        &["isocalendar"],
        "write `iso_week({0})` and `iso_year({0})`",
    ),
    call(
        &["last_day"],
        "write `add_months(date_trunc(\"month\", {0}), 1) - days(1)`",
    ),
    call(
        &["monthrange"],
        "the last day of a month is `add_months(date_trunc(\"month\", day), 1) - days(1)`",
    ),
    takes(
        &["floor"],
        2,
        "the start of an hour is `date_trunc(\"hour\", {0})`",
    ),
    call(
        &[
            "current_timestamp",
            "utcnow",
            "utc_now",
            "datetime.now",
            "datetime.utcnow",
        ],
        "write `now()` (not on SQLite), the UTC time when the query runs",
    ),
    call(&["now"], "write `now()` in lowercase (not on SQLite)"),
    call(
        &["today", "date.today"],
        "write `date_of(now())` (not on SQLite), the UTC date when the query runs",
    ),
    call(
        &["dayofweek"],
        "write `weekday(x)`, Monday 0 to Sunday 6 (pandas `dayofweek`, Python `weekday()`); MySQL \
         `DAYOFWEEK`, Sunday 1 to Saturday 7, is `(weekday(x) + 1) % 7 + 1`",
    ),
    call(
        &["day_of_week"],
        "write `weekday(x)`, Monday 0 to Sunday 6 (pandas `day_of_week`, Python `weekday()`)",
    ),
    call(
        &["dow"],
        "write `weekday(x)`, Monday 0 to Sunday 6; PostgreSQL `dow`, Sunday 0 to Saturday 6, is \
         `(weekday(x) + 1) % 7`",
    ),
    call(
        &["isodow"],
        "write `weekday(x) + 1` for the ISO day of the week, Monday 1 to Sunday 7; `weekday(x)` is \
         Monday 0 to Sunday 6",
    ),
    call(
        &["weekofyear"],
        "write `iso_week(x)`, the ISO week 1 to 53 (MySQL `WEEKOFYEAR`, pandas `weekofyear`), \
         whose year is `iso_year(x)`",
    ),
    call(
        &["week"],
        "write `iso_week(x)`, the ISO week 1 to 53 that starts on a Monday, whose year is \
         `iso_year(x)`",
    ),
    call(&["dayofyear", "doy"], "write `day_of_year(x)`, 1 to 366"),
    call(&["in_range"], "write the half-open range `a <= ts < b`"),
    call(
        &["ranges_overlap"],
        "write `a_start < b_stop and b_start < a_stop`",
    ),
    call(&["second"], "write `second(ts)` in lowercase"),
    call(
        &["date_part", "extract"],
        "year, quarter, month, day, hour, minute, second, microsecond, weekday, day_of_year, \
         iso_year, iso_week, date_trunc and date_of read a Timestamp's parts",
    ),
    call(
        &["datediff", "date_diff", "timestampdiff", "timediff", "age"],
        "write `b - a`, the Duration from a to b, and `total_seconds(b - a)` for its seconds; \
         `months_between(a, b)` counts whole months",
    ),
    call(
        &["epoch", "unix_timestamp"],
        "write `total_seconds(ts - start)`, the seconds from a Timestamp `start` to `ts`",
    ),
    call(
        &[
            "dateadd",
            "date_add",
            "date_sub",
            "timestampadd",
            "adddate",
            "subdate",
            "addtime",
            "subtime",
        ],
        "write `ts + hours(n)`, `d + days(n)` or `add_months(x, n)`",
    ),
    call(
        &["interval", "timedelta", "duration", "make_interval"],
        "write a Duration with `days(n)`, `hours(n)`, `minutes(n)` or `seconds(n)`",
    ),
    call(
        &["months", "quarters", "years"],
        "write `add_months(x, n)`; a Duration holds no months",
    ),
    call(
        &["to_timestamp", "from_unixtime"],
        "write `ts + seconds(n)` with the Timestamp `ts` that `n` counts from",
    ),
    call(
        &[
            "timezone",
            "convert_tz",
            "at_time_zone",
            "astimezone",
            "tz_convert",
            "from_utc_timestamp",
        ],
        "write `local(i, \"Europe/Paris\")` (not on SQLite) for the Timestamp of an Instant in a zone",
    ),
    call(
        &["to_utc_timestamp", "tz_localize"],
        "write `instant(ts, \"Europe/Paris\")` (not on SQLite) for the Instant of a Timestamp in a zone",
    ),
    call(
        &["time_bucket"],
        "write `date_bin(width, ts)`, such as `date_bin(minutes(15), ts)`",
    ),
    call(
        &["print"],
        "a query gives its rows by itself: name the value in `select`",
    ),
    // Operators, literals and arguments.
    operator(
        &["//"],
        "Pietto has no `//`, and `{0} / {1}` cuts toward zero: write \
         `({0} - ({0} % {1} + {1}) % {1}) / {1}` for Python's `{0} // {1}` of two Ints; a comment \
         starts with `#`",
    ),
    operator(&["** product"], "Pietto has no `**`: write `{0}`"),
    operator(
        &["**"],
        "Pietto has no `**` and no function for this power; the square of {0} is `{0} * {0}`",
    ),
    operator(
        &["&"],
        "Pietto has no `&`: write `and` between two tests; `{0} % 2` is the last bit of a number \
         that is not negative",
    ),
    operator(
        &["|"],
        "Pietto has no `|` between values: write `or` between two tests",
    ),
    operator(&["~"], "Pietto has no `~`: write `not` before a test"),
    operator(
        &["~ pattern"],
        "Pietto has no `~`: write `matches({0|...}, {1|...})` (not on SQLite) for a match by a pattern",
    ),
    operator(
        &["!~ pattern"],
        "Pietto has no `!~`: write `not matches({0|...}, {1|...})` (not on SQLite) for no match by a \
         pattern",
    ),
    operator(
        &["~~ pattern"],
        "Pietto has no `~~`: write `{0|...} like {1|...}`",
    ),
    operator(
        &["!~~ pattern"],
        "Pietto has no `!~~`: write `{0|...} not like {1|...}`",
    ),
    operator(&["^"], "Pietto has no `^` and no function for it"),
    operator(
        &["<<"],
        "Pietto has no `<<`: multiply by the power of two, `{0} * {1|4}`",
    ),
    operator(
        &[">>"],
        "Pietto has no `>>`: divide a number that is not negative by the power of two, \
         `{0} / {1|4}`",
    ),
    operator(
        &["in text"],
        "`in` tests a list or a query: write `contains({1|...}, {0|\"a\"})` for a part of a text",
    ),
    operator(
        &["not in text"],
        "`in` tests a list or a query: write `not contains({1|...}, {0|\"a\"})` for a part of a text",
    ),
    operator(
        &["in list"],
        "write the values in parentheses, `{0} in ({1|\"a\", \"b\"})`",
    ),
    operator(
        &["not in list"],
        "write the values in parentheses, `{0} not in ({1|\"a\", \"b\"})`",
    ),
    operator(
        &["range"],
        "a range is a chain of comparisons: write `{1|1} <= {0} < {2|8}`",
    ),
    operator(
        &["between"],
        "a range is a chain of comparisons: write `{1|2} <= {0} <= {2|5}`",
    ),
    // SQL's `IS TRUE` of a number, which is false for NULL.
    row(
        Kind::Operator,
        &["is True"],
        NUMBERS,
        None,
        "`is` tests None only: write `coalesce({0}, 0) != 0`",
    ),
    row(
        Kind::Operator,
        &["is False"],
        NUMBERS,
        None,
        "`is` tests None only: write `coalesce({0}, 1) == 0`",
    ),
    row(
        Kind::Operator,
        &["is not True"],
        NUMBERS,
        None,
        "`is` tests None only: write `coalesce({0}, 0) == 0`",
    ),
    row(
        Kind::Operator,
        &["is not False"],
        NUMBERS,
        None,
        "`is` tests None only: write `coalesce({0}, 1) != 0`",
    ),
    row(
        Kind::Operator,
        &["is True", "is False", "is not True", "is not False"],
        NO_TRUTH,
        None,
        "`is` tests None only, and `{0}` is neither true nor false: compare it, as in `{0} == {1|...}`",
    ),
    operator(
        &["is True"],
        "`is` tests None only: write `coalesce({0}, False)`",
    ),
    operator(
        &["is False"],
        "`is` tests None only: write `not coalesce({0}, True)`",
    ),
    operator(
        &["is not True"],
        "`is` tests None only: write `not coalesce({0}, False)`",
    ),
    operator(
        &["is not False"],
        "`is` tests None only: write `coalesce({0}, True)`",
    ),
    operator(&["is value"], "`is` tests None only: write `{0} == {1|0}`"),
    operator(
        &["if without else"],
        "every `if` has its `else`: write `{0|1 if x > 5} else None`",
    ),
    operator(
        &["dict"],
        "Pietto has no dict: write `{0|1 if x == \"A\" else 2 if x == \"B\" else 0}`, or join a \
         table of the pairs",
    ),
    operator(
        &["list"],
        "Pietto has no list of fields: write `{0|x + y}` for their sum",
    ),
    operator(&["join list"], "write `concat({0|x, \",\", y})`"),
    operator(&["startswith tuple"], "write `{0}`"),
    operator(
        &["f\"\""],
        "Pietto has no f-string: write `concat(x, \": \", y)`, with `Text(n)` around an Int",
    ),
    operator(
        &["r\"\""],
        "a pattern is an ordinary text: write it without `r`, and each `\\` twice",
    ),
    operator(
        &["b\"\""],
        "a text is written between `\"` without a letter",
    ),
    operator(
        &["\"\"\""],
        "a text stands on one line between `\"`; a comment starts with `#`",
    ),
    operator(&["\"\" \"\""], "write one text, `{0|\"ab\"}`"),
    operator(
        &["doubled quote"],
        "a quote in a text is not doubled: write `{0|\"it's\"}`",
    ),
    operator(
        &["[::-1]"],
        "no function turns a text round; `order by {key desc}` turns rows round",
    ),
    operator(
        &["from x[]"],
        "the first rows of a relation are `order by {key}` with `limit {0|3}`",
    ),
    operator(
        &["type[]"],
        "a type has no `[ ]`: a field that can be None is `Int | None`, and a list comes from \
         `collect`",
    ),
    operator(
        &["def[]"],
        "a function has no type parameters: write one `def` for each type",
    ),
    operator(
        &["def(*)"],
        "a function names each parameter, and a call each argument",
    ),
    operator(
        &[":="],
        "a value gets its name in a line of its own, `let {0} = m + 1`, before `where` and `select`",
    ),
    operator(
        &["lambda"],
        "a function has a name: `def next(x: Int) -> Int: return x + 1`",
    ),
    operator(
        &["name="],
        "the arguments of a function have no names, as in `round(d, 1)`; `==` compares",
    ),
    operator(
        &["max default=", "min default="],
        "write `coalesce({2|max}({0}), {1|0})`",
    ),
    operator(
        &["max key=call"],
        "the row with the largest key has the number 1 in \
         `row_number() window(order by {1|...} desc, {key})`, with a `partition by` in each group",
    ),
    operator(
        &["min key=call"],
        "the row with the smallest key has the number 1 in \
         `row_number() window(order by {1|...}, {key})`, with a `partition by` in each group",
    ),
    operator(
        &["max key="],
        "write `first({0}, order by {1} desc, {key})` (not on MySQL)",
    ),
    operator(
        &["min key="],
        "write `first({0}, order by {1}, {key})` (not on MySQL)",
    ),
    operator(
        &["replace day="],
        "the first day of the month is `date_trunc(\"month\", {0})`",
    ),
    operator(
        &["replace month="],
        "the first day of the year is `date_trunc(\"year\", {0})`",
    ),
    operator(
        &["replace hour="],
        "the start of the day is `date_trunc(\"day\", {0})`",
    ),
    operator(
        &["replace minute="],
        "the start of the hour is `date_trunc(\"hour\", {0})`",
    ),
    operator(
        &["replace part="],
        "no function sets a part of a day or a time: `date_trunc(\"month\", {0})` is the start of its \
         month, and a Duration such as `days(n)` goes on from it",
    ),
    operator(&["relativedelta months="], "write `add_months({0}, {1})`"),
    operator(
        &["relativedelta years="],
        "write `add_months({0}, {1})`, twelve months for each year",
    ),
    operator(&["relativedelta=", "timedelta="], "write `{0}`"),
    operator(
        &["merge_asof on="],
        "write `asof left join b on a.usr == b.usr and a.ts >= b.ts` after `from a`; it reads the \
         latest row before, never a later one",
    ),
    // Operands of a type that an operator or a function does not take.
    row(
        Kind::Operator,
        &["condition"],
        NUMBERS,
        None,
        "a condition is a test: write `{0} != 0`",
    ),
    row(
        Kind::Operator,
        &["condition"],
        &["Text"],
        None,
        "a condition is a test: write `{0} != \"\"`",
    ),
    operator(
        &["condition"],
        "a condition is a test: write `{0} is not None`",
    ),
    row(
        Kind::Operator,
        &["or"],
        &["Text"],
        None,
        "`or` joins two tests: write `coalesce({0}, {1|\"none\"})`, or \
         `coalesce(nullif({0}, \"\"), {1|\"none\"})` to replace the empty text too",
    ),
    row(
        Kind::Operator,
        &["or"],
        NUMBERS,
        None,
        "`or` joins two tests: write `coalesce({0}, {1|0})`, or `coalesce(nullif({0}, 0), {1|0})` \
         to replace 0 too",
    ),
    operator(
        &["or"],
        "`or` joins two tests: write `coalesce({0}, {1|...})`",
    ),
    operator(
        &["second value"],
        "each side of `or` is a test of its own: write `{0} in ({1})`, with each further value in the \
         list",
    ),
    operator(
        &["not second value"],
        "each side of `and` is a test of its own: write `{0} not in ({1})`, with each further value \
         in the list",
    ),
    operator(&["* text"], "write `concat({0})`"),
    operator(
        &["* text often"],
        "no function repeats a text; `concat({0}, {0})` joins two copies of it",
    ),
    operator(
        &["round digits"],
        "write `round({0} * {1|100.0}) / {1|100.0}` (not on SQLite), or declare the field a Decimal",
    ),
    operator(
        &["round Int"],
        "write `round(Decimal({0}) / {1|10}, 0, \"half_even\") * {1|10}`; the result is a Decimal",
    ),
    operator(
        &["round whole"],
        "`{0}` is an Int, which has nothing to round",
    ),
    operator(
        &["sign Float"],
        "write `1 if {0} > 0.0 else -1 if {0} < 0.0 else 0`, which is 0 for None",
    ),
    operator(
        &["replace count"],
        "`replace({0}, {1|\"a\"}, {2|\"x\"})` replaces every one; no function replaces the first \
         few",
    ),
    operator(
        &["max Text"],
        "write `first({0|...}, order by {0|...} desc, {key})` (not on MySQL)",
    ),
    operator(
        &["min Text"],
        "write `first({0|...}, order by {0|...}, {key})` (not on MySQL)",
    ),
    operator(&["avg Bool"], MEAN_OF_TESTS),
    operator(&["sum start"], "a total that starts at 0 is `sum({0})`"),
    operator(&["len group"], "the number of rows of a group is `count()`"),
    operator(&["calendar part"], "write `{1}({0})`"),
    // Statements.
    statement(
        &["class", "@"],
        "rows have a `shape {0|Order}:`, a closed list of values an `enum {0|Order}:`",
    ),
    statement(
        &["for", "while", "+="],
        "a query has no steps: a total is `sum(x)`, one row for each value `group by`, a value of \
         an earlier row `lag(x)`",
    ),
    statement(
        &["try", "except", "finally", "raise", "assert"],
        "no value is caught: compute it behind a test, `n / m if m != 0 else None`; a rule about \
         the data is a `check`",
    ),
    statement(
        &["match", "if", "elif", "else"],
        "a choice is an expression, `\"big\" if x > 3 else \"small\"`, also behind the one \
         `return` of a function",
    ),
    statement(
        &["import"],
        "names come from a file of the project, each with its kind: \
         `from \"file.pietto\" import (source name)`",
    ),
    statement(
        &["name ="],
        "a value gets its name with `let`: `let {0|x} = m + 1`, before `where` and `select`",
    ),
    statement(
        &["def ="],
        "a function is one `return`, which holds the whole value",
    ),
    statement(
        &["print"],
        "a query gives its rows by itself: name the value in `select`",
    ),
];

/// The tokens on each side of an error that its message reads: a message costs the same however long
/// its line is.
const NEAR: usize = 200;

/// The modules and types whose name stands before a function, not a value: `re.search`,
/// `np.where`, `str.lower`.
const MODULES: &[&str] = &[
    "F",
    "calendar",
    "collections",
    "date",
    "datetime",
    "decimal",
    "dt",
    "func",
    "functools",
    "heapq",
    "itertools",
    "math",
    "np",
    "numpy",
    "operator",
    "pandas",
    "pd",
    "pl",
    "polars",
    "re",
    "scipy",
    "statistics",
    "stats",
    "str",
    "time",
];

/// A call as the table knows it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Callee {
    /// The receiver of `x.word()`; none for `word(x)` and `module.word(x)`.
    pub receiver: Option<String>,
    /// The lowercase names to look for, the more specific one first.
    pub words: Vec<String>,
}

/// How the table reads the callee `name`, whose lowercase is `lowered`. `names` says whether a
/// text names a value of the row.
#[must_use]
pub fn callee(name: &str, lowered: &str, names: impl Fn(&str) -> bool) -> Callee {
    let mut words = vec![lowered.to_owned()];
    let (Some((head, _)), Some((_, tail))) = (name.rsplit_once('.'), lowered.rsplit_once('.'))
    else {
        return Callee {
            receiver: None,
            words,
        };
    };
    // `str.contains` of pandas, and `datetime.now` behind a module.
    if let Some((_, owned)) = (lowered.rsplit_once('.'))
        .and_then(|(before, _)| before.rsplit_once('.'))
        .and_then(|(before, _)| lowered.split_at_checked(before.len() + 1))
    {
        words.push(owned.to_owned());
    }
    words.push(tail.to_owned());
    let root = head.split_once('.').map_or(head, |(root, _)| root);
    // The accessors of pandas, `t.str.lower()` and `ts.dt.floor("h")`.
    let bare = (head.strip_suffix(".str").or(head.strip_suffix(".dt"))).filter(|_| !names(head));
    let receiver = bare.unwrap_or(head);
    // A module can own a namespace or a type, as in np.char.lower or pd.Series.abs.
    if !names(receiver) && !names(root) && MODULES.contains(&root) {
        return Callee {
            receiver: None,
            words,
        };
    }
    Callee {
        receiver: Some(receiver.to_owned()),
        words,
    }
}

/// A way, and the call to write for the whole expression where it gives the same value.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Way {
    pub text: String,
    pub call: Option<String>,
    /// Whether nothing is left open: a way with a `...` of this module's is no suggestion.
    pub whole: bool,
}

/// What a way knows of the order of the rows.
#[derive(Debug, Clone, Copy, Default)]
pub struct Order<'a> {
    /// The fields of a `unique(...)` key of the rows, none of which may be None; empty where it is
    /// not known.
    pub key: &'a [String],
    /// Whether the rows are those of a source, the only ones that `first` and `last` read.
    pub source: bool,
    /// Whether the rows are those of a JOIN, which no `first` or `last` reads.
    pub joined: bool,
    /// The operands that name a computed `let`, which `first` and `last` do not read.
    pub computed: &'a [String],
}

/// The way of `word`, whose first operand has the type `of` (empty where it is not known). An
/// operand that a message does not repeat is None.
#[must_use]
pub fn way(kind: Kind, word: &str, of: &str, operands: &[Option<String>]) -> Option<Way> {
    ordered_way(kind, word, of, operands, Order::default())
}

/// [`way`] over rows whose `order` is known.
#[must_use]
pub fn ordered_way(
    kind: Kind,
    word: &str,
    of: &str,
    operands: &[Option<String>],
    order: Order<'_>,
) -> Option<Way> {
    let row = row_of(kind, word, of, operands.len())?;
    let first = ["first(", "last("]
        .iter()
        .any(|call| row.text.contains(call));
    let key = if first && !order.source {
        &[]
    } else {
        order.key
    };
    let operands: Vec<_> = (operands.iter().cloned())
        .map(|operand| operand.filter(|name| !first || !order.computed.contains(name)))
        .collect();
    let operands = operands.as_slice();
    if first && order.joined {
        let why = row.text.split_once("write `").map_or("", |(why, _)| why);
        let (_, order) = row.text.split_once("order by ")?;
        let (order, _, _) = filled(kind, order.split_once(')')?.0, operands, &[]);
        let ends = if row.text.contains("last(") {
            "the reverse of an order that ends"
        } else {
            "an order that ends"
        };
        return Some(Way {
            text: format!("{why}{}", numbered_rows(&order, ends)),
            call: None,
            whole: false,
        });
    }
    let (mut text, _, whole) = filled(kind, row.text, operands, key);
    // The call of the row, not of the text: an operand may hold a backtick.
    let code = row.text.strip_prefix("write `").and_then(|rest| {
        let (code, _) = rest.split_once('`')?;
        // Without a place of an operand, only a call that takes nothing is what the person means.
        (code.contains('{') || (code.contains("()") && !code.contains(','))).then_some(code)
    });
    let mut call = code
        .map(|code| filled(kind, code, operands, key))
        .and_then(|(code, own, _)| (own && is_one_call(&code)).then_some(code));
    let places = places(row.text);
    if places < operands.len() && (places > 0 || code.is_some()) {
        text.push_str(&leaves_out(&operands[places..]));
        call = None;
    }
    if key.is_empty() && row.text.contains("{key") {
        text.push_str("; the order has to end in a unique key");
    }

    Some(Way { text, call, whole })
}

/// The way for `first` and `last` over the rows of a JOIN: number the rows in the `order`, as far as it
/// is known. `ends` begins what the message asks of that order.
#[must_use]
pub fn numbered_rows(order: &str, ends: &str) -> String {
    format!(
        "select `rn = row_number() window(partition by ... order by {order})` with the group keys and \
         {ends} in fields that together are unique in each group, then keep the rows with `rn == 1` in \
         another query that reads this one with `from`"
    )
}

fn row_of(kind: Kind, word: &str, of: &str, count: usize) -> Option<&'static Word> {
    WORDS.iter().find(|row| {
        row.kind == kind
            && row.words.contains(&word)
            && (row.of.is_empty() || row.of.contains(&of))
            && row.operands.is_none_or(|operands| operands == count)
    })
}

/// The way `text` as a suggestion: one with a gap stands in the message alone.
#[must_use]
pub fn suggestion(text: &str) -> Option<&str> {
    // Some older diagnostic paths carry only the text. Repeated literals have no inner quote.
    (!text.split('"').step_by(2).any(|part| part.contains("..."))).then_some(text)
}

/// What a way ends with that has no place for the operands `rest`.
#[must_use]
pub fn leaves_out(rest: &[Option<String>]) -> String {
    match rest.iter().cloned().collect::<Option<Vec<_>>>() {
        Some(rest) => format!("; it leaves out `{}`", rest.join("` and `")),
        None => "; it leaves out the other arguments".to_owned(),
    }
}

/// A positional or named argument as written, for a way that leaves it out.
fn argument_text((name, value): &(Option<&str>, Option<String>)) -> Option<String> {
    let value = value.as_ref()?;
    Some(name.map_or_else(|| value.clone(), |name| format!("{name}={value}")))
}

/// The number of operands that `text` has a place for.
fn places(text: &str) -> usize {
    let digit = |rest: &str| rest.bytes().next().filter(u8::is_ascii_digit);
    (text.split('{').skip(1).filter_map(digit))
        .map(|digit| usize::from(digit - b'0') + 1)
        .max()
        .unwrap_or_default()
}

/// The product that is `factor` to the small whole `power`.
#[must_use]
pub fn product(factor: &str, power: &str) -> Option<String> {
    let count = (power.parse::<usize>().ok()).filter(|count| (2..=4).contains(count))?;
    Some(vec![factor; count].join(" * "))
}

/// The literal of the text `value`, if it is one that a message can repeat.
#[must_use]
pub fn text_literal(value: &str) -> Option<String> {
    let plain = |c: char| {
        (c.is_ascii_graphic() || c.is_alphanumeric() || c == ' ') && !matches!(c, '"' | '\\')
    };
    (value.len() <= 40 && value.chars().all(plain)).then(|| format!("\"{value}\""))
}

/// A string literal with double quotes and the same value: an escaped single quote loses its
/// backslash, a double quote gains one.
#[must_use]
pub fn double_quoted(text: &str) -> String {
    let mut inner = text.chars();
    inner.next();
    inner.next_back();
    let mut written = String::from("\"");
    while let Some(c) = inner.next() {
        if c == '\\' {
            match inner.next() {
                Some('\'') => written.push('\''),
                Some(next) => {
                    written.push('\\');
                    written.push(next);
                }
                None => written.push('\\'),
            }
        } else if c == '"' {
            written.push_str("\\\"");
        } else {
            written.push(c);
        }
    }
    written.push('"');
    written
}

/// The filled text, whether all places use the person's operands and whether none is open.
/// An example is complete enough for a suggestion, never for an edit.
fn filled(
    kind: Kind,
    text: &str,
    operands: &[Option<String>],
    key: &[String],
) -> (String, bool, bool) {
    let mut out = String::with_capacity(text.len());
    let mut own = true;
    let mut whole = true;
    let mut rest = text;
    while let Some((before, after)) = rest.split_once('{') {
        let Some((place, after)) = after.split_once('}') else {
            break;
        };
        out.push_str(before);
        rest = after;
        if let Some(order) = place.strip_prefix("key") {
            // `{key desc}` turns each field of the key round.
            own &= !key.is_empty();
            whole &= !key.is_empty();
            let open = ["...".to_owned()];
            let key = if key.is_empty() { &open[..] } else { key };
            out.push_str(
                &(key.iter().map(|field| format!("{field}{order}")))
                    .collect::<Vec<_>>()
                    .join(", "),
            );
            continue;
        }
        let (index, default) = place.split_once('|').unwrap_or((place, ""));
        let index = index.parse::<usize>().unwrap_or_default();
        match operands.get(index) {
            Some(Some(operand)) => out.push_str(operand),
            Some(None) if !default.is_empty() || matches!(kind, Kind::Call | Kind::Method) => {
                own = false;
                whole = false;
                out.push_str("...");
            }
            _ => {
                own = false;
                whole &= default != "...";
                out.push_str(match (default, index) {
                    ("", 0) => "x",
                    ("", _) => "y",
                    (default, _) => default,
                });
            }
        }
    }
    out.push_str(rest);
    (out, own, whole)
}

/// Whether `code` is `name(...)` and nothing after it.
fn is_one_call(code: &str) -> bool {
    let name = code.trim_start_matches(|c: char| c.is_ascii_alphanumeric() || c == '_');
    let mut depth = 0usize;
    let mut quoted = false;
    name.len() < code.len()
        && name.starts_with('(')
        && name.char_indices().all(|(index, c)| {
            quoted ^= c == '"';
            match c {
                '(' if !quoted => depth += 1,
                ')' if !quoted => depth = depth.saturating_sub(1),
                _ => {}
            }
            depth > 0 || index + 1 == name.len()
        })
}

/// The way at a syntax error, and what an editor writes over the tokens from the first to the last.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SyntaxWay {
    pub text: String,
    pub edit: Option<(usize, usize, String)>,
    /// [`Way::whole`].
    pub whole: bool,
}

/// Where a syntax error stands.
#[derive(Debug, Clone, Copy)]
pub struct Place<'a> {
    pub tokens: &'a [Token],
    /// The token of the error.
    pub at: usize,
    /// The first token of its line.
    pub start: usize,
    /// Whether an `else` is missing there, a relation body reads its next clause there, and a
    /// function its `return`.
    pub wants_else: bool,
    pub in_relation: bool,
    pub in_function: bool,
    /// The one relation read here, the shape of the rows read here, and what the file declares about
    /// the fields of its sources.
    pub(crate) source: Option<&'a str>,
    pub(crate) shape: Option<&'a str>,
    pub(crate) known: Option<&'a SourceKeys<'a>>,
}

/// Direct sources, their shape fields and the first non-null unique key of each shape.
#[derive(Debug, Clone, Default)]
pub(crate) struct SourceKeys<'a> {
    sources: HashMap<&'a str, &'a str>,
    fields: HashMap<(&'a str, &'a str), &'a str>,
    keys: HashMap<&'a str, Vec<String>>,
    /// The type that each alias of the file names, and `enum` for the name of each enum.
    types: HashMap<&'a str, &'a str>,
}

pub(crate) fn source_keys(tokens: &[Token]) -> SourceKeys<'_> {
    let mut known = SourceKeys::default();
    let mut nullable: Vec<&str> = Vec::new();
    let mut shape = "";
    for line in tokens.split(|token| is_layout(token.token_type)) {
        let word = |index: usize| line.get(index).map_or("", Token::text_or_empty);
        let has = |text: &str| line.iter().any(|token| token.text_or_empty() == text);
        match (word(0), word(1), word(2)) {
            // A field can have the name of a keyword.
            ("shape", name, _) if name != ":" => {
                shape = name;
                nullable.clear();
            }
            ("type", name, "=") => {
                known.types.insert(name, word(3));
                shape = "";
            }
            ("enum", name, _) if name != ":" => {
                known.types.insert(name, "enum");
                shape = "";
            }
            ("source", name, ":") => {
                known
                    .sources
                    .entry(name)
                    .and_modify(|s| *s = "")
                    .or_insert(word(3));
                shape = "";
            }
            (name, ":", ty) if !shape.is_empty() && !ty.is_empty() => {
                known
                    .fields
                    .entry((shape, name))
                    .and_modify(|t| *t = "")
                    .or_insert(ty);
                if has("?") || has("None") {
                    nullable.push(name);
                }
            }
            (_, "=", "unique") if !shape.is_empty() => {
                let fields = line.iter().skip(4).map(Token::text_or_empty);
                let fields: Vec<_> = fields
                    .filter(|field| !matches!(*field, "," | ")"))
                    .collect();
                if !fields.iter().any(|field| nullable.contains(field)) {
                    let fields = fields.into_iter().map(str::to_owned).collect();
                    known.keys.entry(shape).or_insert(fields);
                }
            }
            _ if line.first().is_some_and(|token| token.column == 0) => shape = "",
            _ => {}
        }
    }
    known
}

/// The one relation whose rows the token at `at` stands over, and their shape: the relation that the
/// last `from` before it in its declaration reads, where no JOIN follows, or that of a model. A `check`
/// of a shape reads the fields of the shape alone.
#[must_use]
pub(crate) fn rows_at<'a>(
    tokens: &'a [Token],
    at: usize,
    known: &SourceKeys<'a>,
) -> (Option<&'a str>, Option<&'a str>) {
    let from = at.saturating_sub(4 * NEAR);
    let lines = tokens.get(from..at).unwrap_or(&[]);
    for (index, token) in lines.iter().enumerate().rev() {
        let next = lines.get(index + 1).map(Token::text_or_empty);
        // In parentheses a line of the source can begin in column 0 too.
        let first = token.column == 0
            && (tokens[..from + index].last()).is_none_or(|before| is_layout(before.token_type));
        let relation = match (token.text_or_empty(), first) {
            _ if is_layout(token.token_type) => continue,
            ("from", _) | ("model", true) => next,
            ("shape", true) => return (None, next),
            ("join" | "query" | "table", _) | (_, true) => break,
            _ => continue,
        };
        let shape = relation.and_then(|relation| known.sources.get(relation).copied());
        return (relation, shape);
    }
    (None, None)
}

/// The way at a syntax error that a word of Python makes.
#[must_use]
pub fn syntax_way(place: Place<'_>) -> Option<SyntaxWay> {
    place
        .statement()
        .or_else(|| place.literal())
        .or_else(|| place.bracket())
        .or_else(|| place.argument())
        .or_else(|| place.operator())
}

/// The way for a `{` at `at` of `tokens`, whose line begins at `start`, that holds values and starts
/// no block, and the `}` that belongs to it.
#[must_use]
pub fn brace_way(tokens: &[Token], at: usize, start: usize) -> Option<(SyntaxWay, Option<usize>)> {
    let place = Place {
        tokens,
        at,
        start,
        wants_else: false,
        in_relation: false,
        in_function: false,
        source: None,
        shape: None,
        known: None,
    };
    let close = place.closing(at);
    let before = place.word(at.checked_sub(1).filter(|&before| before >= start)?);
    let way = if before == "in" || (before == "(" && at >= 2 && place.word(at - 2) == "isin") {
        place.listed(close)
    } else if before == "(" && at >= 2 && place.word(at - 2) == "translate" {
        let text = place.before(at.saturating_sub(3)).map(|(_, text)| text);
        SyntaxWay::of(way(Kind::Call, "translate", "", &[text])?)
    } else if matches!(before, "=" | "(" | "[" | ",") || is_operator(before) {
        let choice = close.and_then(|close| place.choice(close));
        SyntaxWay::of(way(Kind::Operator, "dict", "", optional(&choice))?)
    } else {
        return None;
    };
    Some((way, close))
}

/// The operand where there is one, else none: the row's example stands for it.
fn optional(operand: &Option<String>) -> &[Option<String>] {
    operand
        .as_ref()
        .map_or(&[], |_| std::slice::from_ref(operand))
}

fn is_operator(word: &str) -> bool {
    matches!(
        word,
        "+" | "-"
            | "*"
            | "/"
            | "%"
            | "<"
            | ">"
            | "=="
            | "!="
            | "<="
            | ">="
            | "and"
            | "or"
            | "not"
            | "if"
            | "else"
            | "where"
            | "return"
            | "on"
    )
}

impl SyntaxWay {
    fn of(way: Way) -> Self {
        Self {
            text: way.text,
            edit: None,
            whole: way.whole,
        }
    }
}

/// The literal units of semantic::catalog::DURATION_UNITS, in microseconds.
fn duration_scale(unit: &str) -> Option<i128> {
    Some(match unit {
        "weeks" => 604_800_000_000,
        "days" => 86_400_000_000,
        "hours" => 3_600_000_000,
        "minutes" => 60_000_000,
        "seconds" => 1_000_000,
        "milliseconds" => 1_000,
        "microseconds" => 1,
        _ => return None,
    })
}

/// A written count must give an exact, representable Duration, even after combining units.
fn duration_literal(unit: &str, count: &str, whole: bool) -> bool {
    let (integer, fraction) = count.split_once('.').unwrap_or((count, ""));
    let fraction = fraction.trim_end_matches('0');
    if whole && !fraction.is_empty() {
        return false;
    }
    let Some(scale) = u32::try_from(fraction.len())
        .ok()
        .and_then(|n| 10_i128.checked_pow(n))
    else {
        return false;
    };
    let micros = format!("{integer}{fraction}")
        .parse::<i128>()
        .ok()
        .and_then(|n| n.checked_mul(duration_scale(unit)?));
    micros.is_some_and(|n| n % scale == 0 && (n / scale).unsigned_abs() < 1_000_000_000_000_000_000)
}

impl Place<'_> {
    /// Only a field of the rows read here can supply a declared type at a syntax error.
    fn field_type(&self, name: &str) -> Option<&str> {
        let field = match name.split_once('.') {
            Some((row, field))
                if self.source == Some(row) || self.generator_over(row) == Some("group") =>
            {
                field
            }
            Some(_) => return None,
            None => name,
        };
        self.type_of(self.shape?, field)
    }

    /// [`Self::field_type`], and that of a field of another source: in the rows of a JOIN and in an
    /// `any(...)`.
    fn declared_type(&self, name: &str) -> Option<&str> {
        self.field_type(name).or_else(|| {
            let (row, field) = name.split_once('.')?;
            self.type_in(self.generator_over(row).unwrap_or(row), field)
        })
    }

    /// The type that the file declares for the `field` of `source`.
    fn type_in(&self, source: &str, field: &str) -> Option<&str> {
        self.type_of(self.known?.sources.get(source)?, field)
    }

    /// The type that the file declares for the `field` of `shape`.
    fn type_of(&self, shape: &str, field: &str) -> Option<&str> {
        let known = self.known?;
        let named = known.fields.get(&(shape, field)).copied();
        // An alias can name another one.
        std::iter::successors(named, |ty| known.types.get(ty).copied())
            .take(NEAR)
            .last()
            .filter(|ty| !ty.is_empty())
    }

    /// What a generator on this line reads as `binder`: `group` or a relation, and no list of the row.
    fn generator_over(&self, binder: &str) -> Option<&str> {
        let first = self.start.max(self.at.saturating_sub(NEAR));
        (first..self.at + NEAR)
            .take_while(|&index| {
                (self.tokens.get(index)).is_some_and(|token| !is_layout(token.token_type))
            })
            .find(|&index| [0, 1, 2].map(|next| self.word(index + next)) == ["for", binder, "in"])
            .filter(|&index| self.word(index + 4) != ".")
            .map(|index| self.word(index + 3))
    }

    /// `items` only repeats a quote for a complete STRING token.
    fn is_text(&self, value: &str) -> bool {
        value.starts_with(['"', '\'']) || self.field_type(value) == Some("Text")
    }

    /// The way of `word` over the rows here.
    fn way(&self, kind: Kind, word: &str, operands: &[Option<String>]) -> Option<SyntaxWay> {
        let key = (self.shape.zip(self.known)).and_then(|(shape, known)| known.keys.get(shape));
        let order = Order {
            key: key.map_or(&[], Vec::as_slice),
            source: key.is_some(),
            joined: false,
            computed: &[],
        };
        ordered_way(kind, word, "", operands, order).map(SyntaxWay::of)
    }

    /// The text of the token at `index`, empty where a line ends.
    fn word(&self, index: usize) -> &str {
        self.tokens
            .get(index)
            .filter(|token| !is_layout(token.token_type))
            .map_or("", Token::text_or_empty)
    }

    fn here(&self) -> &str {
        self.word(self.at)
    }

    /// The word `back` tokens before the error on its line.
    fn back(&self, back: usize) -> &str {
        (self.at.checked_sub(back))
            .filter(|&index| index >= self.start)
            .map_or("", |index| self.word(index))
    }

    fn is_type(&self, index: usize, token_type: i32) -> bool {
        (self.tokens.get(index)).is_some_and(|token| token.token_type == token_type)
    }

    /// The operator of PostgreSQL that starts here and compares a text with a pattern.
    fn pattern(&self) -> Option<&'static str> {
        let next =
            |ahead: usize| self.word(self.at + ahead) == "~" && self.touches(self.at + ahead);
        Some(match (self.here(), next(1), next(1) && next(2)) {
            ("~", false, _) => "~ pattern",
            ("~", true, _) => "~~ pattern",
            ("!", true, false) => "!~ pattern",
            ("!", true, true) => "!~~ pattern",
            _ => return None,
        })
    }

    /// Whether the token at `index` follows the one before it without a space.
    fn touches(&self, index: usize) -> bool {
        let Some([left, right]) = (index.checked_sub(1))
            .and_then(|before| self.tokens.get(before..=index))
            .and_then(|pair| <&[Token; 2]>::try_from(pair).ok())
        else {
            return false;
        };
        left.line == right.line
            && left.column + left.text_or_empty().chars().count() as i64 == right.column
    }

    fn is_name(&self, index: usize) -> bool {
        let word = self.word(index);
        word.starts_with(|c: char| c.is_ascii_alphabetic() || c == '_')
            && !matches!(
                word,
                "and" | "or" | "not" | "in" | "is" | "if" | "else" | "None" | "True" | "False"
            )
    }

    /// Whether a value ends at `index`: a field, which can have the name of a keyword, a literal or
    /// a `)`.
    fn ends_value(&self, index: usize) -> bool {
        let word = self.word(index);
        let field = self.is_name(index)
            && (!EXPRESSION_WORDS.contains(&word) || self.word(index.saturating_sub(1)) == ".");
        field || word == ")" || self.is_type(index, p::NUMBER) || self.is_type(index, p::STRING)
    }

    /// The literal at `index`, if it is one that a message can repeat.
    fn literal_text(&self, index: usize) -> Option<&str> {
        let word = self.word(index);
        ((self.is_type(index, p::NUMBER) || self.is_type(index, p::STRING))
            && word.chars().count() <= 40)
            .then_some(word)
    }

    /// The name or literal that ends before `end`, with its first token.
    fn operand(&self, end: usize) -> Option<(usize, String)> {
        let mut first = end.checked_sub(1).filter(|&index| index >= self.start)?;
        let text = if let Some(text) = self.literal_text(first) {
            text.to_owned()
        } else if self.is_name(first) {
            let mut text = self.word(first).to_owned();
            let end = first;
            while first >= self.start + 2
                && self.word(first - 1) == "."
                && self.is_name(first - 2)
                && end - first < 8
            {
                text = format!("{}.{text}", self.word(first - 2));
                first -= 2;
            }
            text
        } else {
            return None;
        };
        Some((first, text))
    }

    /// [`Self::operand`]; none where an operator that binds tighter than a sum reads it too.
    fn before(&self, end: usize) -> Option<(usize, String)> {
        let (first, text) = self.operand(end)?;
        let ahead = first.checked_sub(1).filter(|&index| index >= self.start);
        let ahead = ahead.map_or("", |index| self.word(index));
        let sign = ahead == "-" && {
            let left = first.checked_sub(2).filter(|&index| index >= self.start);
            !left.is_some_and(|left| self.ends_value(left))
        };
        (!sign && !matches!(ahead, "*" | "/" | "%" | ".")).then_some((first, text))
    }

    /// Whether the operand that starts at `first` is a later term of a sum.
    fn in_sum(&self, first: usize) -> bool {
        first > self.start + 1
            && matches!(self.word(first - 1), "+" | "-")
            && self.ends_value(first - 2)
    }

    /// [`Self::before`] with the whole sum of such operands, which `is` and `in` read.
    fn sum_before(&self, end: usize) -> Option<(usize, String)> {
        let (mut first, _) = self.before(end)?;
        while self.in_sum(first) && end - first < NEAR {
            (first, _) = self.before(first - 1)?;
        }
        Some((first, self.source(first, end)?))
    }

    /// The name or literal that starts at `first`, with its last token; none where more of the
    /// expression belongs to it.
    fn after(&self, first: usize) -> Option<(usize, String)> {
        let mut last = first;
        let text = if let Some(text) = self.literal_text(first) {
            text.to_owned()
        } else if self.is_name(first) {
            let mut text = self.word(first).to_owned();
            while self.word(last + 1) == "." && self.is_name(last + 2) && last - first < 8 {
                text = format!("{text}.{}", self.word(last + 2));
                last += 2;
            }
            text
        } else {
            return None;
        };
        let next = self.word(last + 1);
        let power = next == "*" && self.word(last + 2) == "*";
        (!power && !matches!(next, "." | "(" | "[" | "{") && !self.is_name(last + 1))
            .then_some((last, text))
    }

    /// The bracket that closes the one at `open`, also on a later line.
    fn closing(&self, open: usize) -> Option<usize> {
        let mut depth = 0usize;
        for index in open..self.tokens.len().min(open + NEAR) {
            match self.word(index) {
                "(" | "[" | "{" => depth += 1,
                ")" | "]" | "}" => {
                    depth = depth.saturating_sub(1);
                    if depth == 0 {
                        return Some(index);
                    }
                }
                _ => {}
            }
        }
        None
    }

    /// The `(` that is open before `end` on its line.
    fn opening(&self, end: usize) -> Option<usize> {
        let mut depth = 0usize;
        for index in (self.start.max(end.saturating_sub(NEAR))..end).rev() {
            match self.word(index) {
                ")" | "]" | "}" => depth += 1,
                "(" | "[" | "{" if depth > 0 => depth -= 1,
                "(" => return Some(index),
                "[" | "{" => return None,
                _ => {}
            }
        }
        None
    }

    /// The source from `first` to before `end`, which stand on one line.
    fn source(&self, first: usize, end: usize) -> Option<String> {
        let tokens =
            (self.tokens.get(first..end)).filter(|part| (1..=NEAR).contains(&part.len()))?;
        let mut text = String::new();
        let mut column = tokens.first()?.column;
        for token in tokens {
            if is_layout(token.token_type) || token.line != tokens.first()?.line {
                return None;
            }
            for _ in column..token.column {
                text.push(' ');
            }
            text.push_str(token.text_or_empty());
            column = token.column + token.text_or_empty().chars().count() as i64;
        }
        (text.chars().count() <= 60).then_some(text)
    }

    /// The names and literals between `open` and `close`, one for each comma; none if there is
    /// anything else.
    fn items(&self, open: usize, close: usize) -> Option<Vec<String>> {
        let items: Option<Vec<_>> = (self.arguments(open, close, false).into_iter())
            .map(|(name, value)| value.filter(|_| name.is_none()))
            .collect();
        items.filter(|items| (1..=8).contains(&items.len()))
    }

    /// The arguments between `open` and `close`, each with its name and its value: a name or a
    /// literal, also with a sign, and none for more than that.
    /// A note can name a Bool and None even where the way cannot use them.
    fn arguments(
        &self,
        open: usize,
        close: usize,
        note: bool,
    ) -> Vec<(Option<&str>, Option<String>)> {
        let mut arguments = Vec::new();
        let mut depth = 0usize;
        let mut first = open + 1;
        for index in open + 1..=close {
            let word = self.word(index);
            if index < close {
                match word {
                    "(" | "[" | "{" => depth += 1,
                    ")" | "]" | "}" => depth = depth.saturating_sub(1),
                    _ => {}
                }
                if depth > 0 || word != "," {
                    continue;
                }
            }
            if let Some(start) = (first..index).find(|&index| !self.word(index).is_empty()) {
                let named = self.is_name(start) && self.word(start + 1) == "=";
                let first = start + if named { 2 } else { 0 };
                let value = if note
                    && first + 1 == index
                    && matches!(self.word(first), "True" | "False" | "None")
                {
                    Some(self.word(first).to_owned())
                } else {
                    self.value(first, index)
                };
                arguments.push((named.then(|| self.word(start)), value));
            }
            first = index + 1;
        }
        arguments
    }

    /// What follows the arguments used by the way, even in a call after another call.
    fn remaining(&self, open: usize, used: usize) -> Vec<Option<String>> {
        if self.word(open) != "(" {
            return Vec::new();
        }
        let Some(close) = self.closing(open) else {
            return vec![None];
        };
        self.arguments(open, close, true)
            .iter()
            .skip(used)
            .map(argument_text)
            .collect()
    }

    /// The name or literal, also with a sign, that stands alone from `first` to before `end`.
    fn value(&self, first: usize, end: usize) -> Option<String> {
        let sign = self.word(first) == "-";
        let (last, text) = self.after(first + usize::from(sign))?;
        (last + 1..end)
            .all(|index| self.word(index).is_empty())
            .then(|| if sign { format!("-{text}") } else { text })
    }

    /// `x in [1, 2]`, `x not in {1, 2}` and `x.isin([1, 2])`, whose list opens at the error.
    fn listed(&self, close: Option<usize>) -> SyntaxWay {
        let negated = self.back(2) == "not";
        let named = self.back(1) == "(";
        let end = self
            .at
            .saturating_sub(if named { 3 } else { 1 + usize::from(negated) });
        let field = if named {
            self.before(end)
        } else {
            self.sum_before(end)
        };
        let field = field.map(|(_, text)| text);
        let values = close.and_then(|close| self.items(self.at, close));
        let values = values.filter(|values| {
            let name = |c: char| c.is_ascii_alphabetic() || c == '_';
            (values.iter()).all(|value| !value.trim_start_matches('-').starts_with(name))
        });
        // One value needs its comma, as in Python.
        let values = values.map(|values| {
            let comma = if values.len() == 1 { "," } else { "" };
            format!("{}{comma}", values.join(", "))
        });
        let word = if negated && !named {
            "not in list"
        } else {
            "in list"
        };
        let edit = (values.as_ref().zip(close))
            // An edit over several lines could drop a comment.
            .filter(|&(_, close)| !named && self.source(self.at, close + 1).is_some())
            .map(|(values, close)| (self.at, close, format!("({values})")));
        let mut operands = vec![field, values];
        if named {
            operands.extend(self.remaining(self.at - 1, 1));
        }
        let way = way(Kind::Operator, word, "", &operands);
        SyntaxWay {
            whole: way.as_ref().is_some_and(|way| way.whole),
            text: way.map(|way| way.text).unwrap_or_default(),
            edit,
        }
    }

    /// The conditional that reads the pairs of a dict that closes at `close`: of `{...}[x]`, or of
    /// `{...}.get(x, y)`.
    fn choice(&self, close: usize) -> Option<String> {
        let (key, default) = if self.word(close + 1) == "[" {
            let (last, key) = self.after(close + 2)?;
            (self.word(last + 1) == "]").then_some((key, "None".to_owned()))?
        } else if self.word(close + 1) == "." && self.word(close + 2) == "get" {
            let open = close + 3;
            match self.items(open, self.closing(open)?)?.as_slice() {
                [key] => (key.clone(), "None".to_owned()),
                [key, default] => (key.clone(), default.clone()),
                _ => return None,
            }
        } else {
            return None;
        };
        let mut pairs = String::new();
        let mut index = self.at + 1;
        while index < close {
            let (name, value) = (self.literal_text(index)?, self.literal_text(index + 2)?);
            let end = self.word(index + 3);
            if self.word(index + 1) != ":" || !(end == "," || index + 3 == close) {
                return None;
            }
            pairs.push_str(&format!("{value} if {key} == {name} else "));
            index += 4;
        }
        let text = format!("{pairs}{default}");
        (!pairs.is_empty() && text.chars().count() <= 120).then_some(text)
    }

    fn statement(&self) -> Option<SyntaxWay> {
        let first = self.word(self.start);
        let second = self.word(self.start + 1);
        let near = self.at.saturating_sub(self.start);
        let found = |word: &str, operand: Option<String>| {
            self.way(Kind::Statement, word, optional(&operand))
        };
        let named = |index| self.is_name(index).then(|| self.word(index).to_owned());
        if near > 1 {
            return None;
        }
        match first {
            // The word is a name of its own where the line goes on as one.
            _ if second == "=" && self.word(self.start + 2) == "lambda" => {
                return self.way(Kind::Operator, "lambda", &[]);
            }
            _ if matches!(second, "=" | ":" | "." | ",")
                && !matches!(first, "try" | "else" | "finally" | "except") => {}
            "class" => return found("class", named(self.start + 1)),
            "@" => return found("@", None),
            "for" | "while" | "try" | "except" | "finally" | "raise" | "assert" | "match"
            | "if" | "elif" | "else" | "print" => return found(first, None),
            "import" | "from" if near == 1 && self.is_name(self.at) && self.here() != "package" => {
                let imports = first == "import"
                    || (self.at..self.at + 8)
                        .take_while(|&index| !self.word(index).is_empty())
                        .any(|index| self.word(index) == "import");
                return imports.then(|| found("import", None))?;
            }
            _ => {}
        }
        if near > 0 || !self.is_name(self.start) {
            return None;
        }
        if matches!(second, "+" | "-" | "*" | "/")
            && self.word(self.start + 2) == "="
            && self.touches(self.start + 2)
        {
            return found("+=", None);
        }
        if second != "=" {
            return None;
        }
        if self.in_function {
            return found("def =", None);
        }
        // A keyword in capitals is told its spelling.
        let lowered = first.to_ascii_lowercase();
        let keyword =
            lowered != first && p::LITERAL_NAMES.contains(&format!("'{lowered}'").as_str());
        (self.in_relation && !keyword).then(|| found("name =", named(self.start)))?
    }

    /// The literals of Python: prefixed, triple and adjacent texts, and `lambda`.
    fn literal(&self) -> Option<SyntaxWay> {
        let found = |word: &str| self.way(Kind::Operator, word, &[]);
        if self.back(1) == "lambda" || self.here() == "lambda" {
            return found("lambda");
        }
        if !self.is_type(self.at, p::STRING) {
            return None;
        }
        // The literals that touch each other here, from `first` to before `end`.
        let touching = |index: usize| self.is_type(index, p::STRING) && self.touches(index);
        let before = (self.at.checked_sub(1)).filter(|&index| self.is_type(index, p::STRING));
        let first = before.filter(|_| touching(self.at)).unwrap_or(self.at);
        let more = (first + 1..first + NEAR).take_while(|&index| touching(index));
        let end = first + 1 + more.count();
        let empty = |index: usize| matches!(self.word(index), "\"\"" | "''");
        // Python's `"""a"""` ends as it begins, and `"""a "b" c"""` holds a word that touches. SQL's
        // `'''a'` is a text that begins with a quote.
        if empty(first)
            && (end - first > 2 && empty(end - 1)
                || end - first > 1 && self.is_name(end) && self.touches(end))
        {
            return found("\"\"\"");
        }
        if let Some(before) = before {
            let quote = self.word(before).get(..1)?;
            // The inside of a literal in the quotes of the first.
            let inner = |index: usize| self.word(index).strip_prefix(quote)?.strip_suffix(quote);
            let one = inner(before)?;
            // SQL doubles a quote in a text, so its literals touch.
            let doubled: Vec<_> = (self.at..end)
                .take_while(|&index| touching(index))
                .map_while(inner)
                .collect();
            let (word, text) = if doubled.is_empty() {
                let other = inner(self.at);
                ("\"\" \"\"", other.map(|other| format!("{one}{other}")))
            } else {
                let rest = doubled.join(&format!("\\{quote}"));
                ("doubled quote", Some(format!("{one}\\{quote}{rest}")))
            };
            let text = text
                .map(|text| double_quoted(&format!("{quote}{text}{quote}")))
                .filter(|text| text.chars().count() <= 60);
            // Python reads literals that touch as one text without the quote, so its author decides.
            let edit = (text.clone())
                .filter(|_| doubled.is_empty())
                .map(|text| (before, self.at, text));
            let way = self.way(Kind::Operator, word, &[text])?;
            return Some(SyntaxWay { edit, ..way });
        }
        if !self.touches(self.at) {
            return None;
        }
        match self.back(1).to_ascii_lowercase().as_str() {
            "f" | "fr" | "rf" => found("f\"\""),
            "r" => found("r\"\""),
            "b" | "u" | "br" | "rb" => found("b\"\""),
            _ => None,
        }
    }

    fn bracket(&self) -> Option<SyntaxWay> {
        if self.here() != "[" {
            return None;
        }
        let found =
            |word: &str, operands: &[Option<String>]| self.way(Kind::Operator, word, operands);
        let close = self.closing(self.at);
        let before = self.back(1);
        if before == "in" || (before == "(" && self.back(2) == "isin") {
            return Some(self.listed(close));
        }
        if before == "(" && self.back(2) == "sum" {
            // `sum([x for ...])` is a generator in brackets.
            let items = self.items(self.at, close?)?;
            let mut operands = vec![Some(items.join(" + "))];
            operands.extend(self.remaining(self.at - 1, 1));
            return found("list", &operands);
        }
        if before == "," {
            let open = self.opening(self.at)?;
            let word = self.word(open.checked_sub(1)?);
            let field = self.after(open + 1).map(|(_, text)| text);
            return (word == "cut").then(|| self.way(Kind::Call, "cut", &[field]))?;
        }
        if !self.is_name(self.at.checked_sub(1)?) {
            return None;
        }
        if self.back(2) == "def" {
            return found("def[]", &[]);
        }
        if matches!(self.back(2), ":" | "->") {
            return found("type[]", &[]);
        }
        let colon = self.word(self.at + 1) == ":";
        if self.word(self.start) == "from" {
            let count = (colon && self.is_type(self.at + 2, p::NUMBER))
                .then(|| self.word(self.at + 2).to_owned());
            return found("from x[]", &[count]);
        }
        (colon
            && self.word(self.at + 2) == ":"
            && self.word(self.at + 3) == "-"
            && self.word(self.at + 4) == "1")
            .then(|| found("[::-1]", &[]))?
    }

    /// A named argument, `*args`, a tuple of prefixes, and what follows a call or a text.
    fn argument(&self) -> Option<SyntaxWay> {
        let found =
            |word: &str, operands: &[Option<String>]| self.way(Kind::Operator, word, operands);
        let text = |found: Option<(usize, String)>| found.map(|(_, text)| text);
        let back = |count: usize| self.at.checked_sub(count).filter(|&at| at >= self.start);
        match self.here() {
            "=" if back(2).is_some()
                && matches!(self.back(2), "(" | ",")
                && self.is_name(self.at - 1)
                && self.word(self.at + 1) != "<" =>
            {
                let open = self.opening(self.at)?;
                // The parentheses of a shape's `check` and of SQL's `NOT` hold a test.
                let callee = open.checked_sub(1).filter(|&index| {
                    let word = self.word(index);
                    self.is_name(index)
                        && !EXPRESSION_WORDS.contains(&word)
                        && word != "check"
                        && !word.eq_ignore_ascii_case("not")
                })?;
                (self.closing(open))
                    .and_then(|close| self.named(callee, &self.arguments(open, close, false)))
                    .or_else(|| found("name=", &[]))
            }
            "*" if matches!(self.back(1), "(" | ",")
                || (self.back(1) == "*" && matches!(self.back(2), "(" | ",")) =>
            {
                let open = self.opening(self.at)?;
                let callee = open.checked_sub(1).filter(|&index| self.is_name(index))?;
                (self.word(callee) != "count" && self.is_name(self.at + 1)
                    || self.word(self.at + 1) == "*")
                    .then(|| found("def(*)", &[]))?
            }
            "," if self.back(2) == "(" && self.back(3) == "(" => {
                let word = self.back(4);
                let field = (self.back(5) == ".")
                    .then(|| text(self.before(self.at.saturating_sub(5))))
                    .flatten();
                let open = self.at.checked_sub(2)?;
                let items = self.closing(open).and_then(|close| self.items(open, close));
                match word {
                    "startswith" | "endswith" => {
                        let function = if word == "endswith" {
                            "ends_with"
                        } else {
                            "starts_with"
                        };
                        let field = field.as_deref().filter(|name| self.is_text(name));
                        let items =
                            items.filter(|items| items.iter().all(|item| self.is_text(item)));
                        let complete = field.is_some() && items.is_some();
                        let field = field.unwrap_or("...");
                        let items = items.unwrap_or_else(|| vec!["...".to_owned()]);
                        let tests: Vec<_> = (items.iter())
                            .map(|item| format!("{function}({field}, {item})"))
                            .collect();
                        let mut operands = vec![Some(tests.join(" or "))];
                        let outer = open.checked_sub(1)?;
                        operands.extend(self.remaining(outer, 1));
                        let mut way = found("startswith tuple", &operands)?;
                        way.whole &= complete;
                        Some(way)
                    }
                    "isin" => Some(Place { at: open, ..*self }.listed(self.closing(open))),
                    _ => None,
                }
            }
            "(" if self.back(1) == "range" && self.back(2) == "in" => {
                let negated = self.back(3) == "not";
                let field = (!negated).then(|| text(self.sum_before(self.at.saturating_sub(2))))?;
                let items = self
                    .closing(self.at)
                    .and_then(|close| self.items(self.at, close));
                let ends = match items.as_deref() {
                    Some([stop]) => Some(("0".to_owned(), stop.clone())),
                    Some([start, stop]) => Some((start.clone(), stop.clone())),
                    _ => None,
                };
                let (start, stop) = ends.unzip();
                found("range", &[field, start, stop])
            }
            "between" if self.back(1) == "." => {
                let field = text(self.before(self.at.saturating_sub(1)));
                let open = self.at + 1;
                let items = self.closing(open).and_then(|close| self.items(open, close));
                let ends = match items.as_deref() {
                    Some([low, high]) => Some((low.clone(), high.clone())),
                    _ => None,
                };
                let (low, high) = ends.unzip();
                found("between", &[field, low, high])
            }
            "." => self.behind(),
            // SQL's casts in capitals. The parser reads `cast(x as type)` to its end.
            word if word.eq_ignore_ascii_case("as") => {
                let open = self.opening(self.at)?;
                let callee = self.word(open.checked_sub(1)?).to_ascii_lowercase();
                matches!(callee.as_str(), "cast" | "try_cast" | "safe_cast")
                    .then(|| self.way(Kind::Call, "cast", &[]))?
            }
            _ => None,
        }
    }

    /// The way of the call of `callee` with a named argument.
    fn named(
        &self,
        callee: usize,
        arguments: &[(Option<&str>, Option<String>)],
    ) -> Option<SyntaxWay> {
        let found =
            |word: &str, operands: &[Option<String>]| self.way(Kind::Operator, word, operands);
        let index = |name: &str| arguments.iter().position(|(own, _)| *own == Some(name));
        let of_name = |name: &str| index(name).and_then(|index| arguments.get(index));
        let others = |start: usize, used: Option<usize>| {
            self.remaining(callee + 1, 0)
                .into_iter()
                .enumerate()
                .skip(start)
                .filter_map(move |(index, arg)| (Some(index) != used).then_some(arg))
        };
        match self.word(callee) {
            name @ ("max" | "min") => {
                // Keep the ordering advice even if the default was written first.
                let selected = index("key").or_else(|| index("default"))?;
                let (argument, value) = arguments.get(selected)?;
                let argument = (*argument)?;
                let first = arguments.first().filter(|(name, _)| name.is_none());
                let rest = others(usize::from(first.is_some()), Some(selected));
                let first = first.and_then(|(_, first)| first.clone());
                // `first` orders by a source field. A Python callable needs an expression
                // over the value instead, and thus a window.
                let mut operands = vec![first.clone()];
                let mut word = format!("{name} {argument}=");
                let mut note = "";
                let of = first.as_deref().and_then(|name| self.field_type(name));
                // A bare Python function still means the function beside a field of
                // the same name. A qualified field such as ev.len names the column.
                let key = value.as_deref().and_then(|name| match name {
                    "len" | "abs" | "ord" | "hash" => None,
                    "str.lower" | "str.upper" | "str.casefold" | "str.strip" | "str.lstrip"
                    | "str.rstrip" | "str.title" | "str.capitalize" | "str.swapcase"
                    | "str.isalnum" | "str.isalpha" | "str.isascii" | "str.isdecimal"
                    | "str.isdigit" | "str.isidentifier" | "str.islower" | "str.isnumeric"
                    | "str.isprintable" | "str.isspace" | "str.istitle" | "str.isupper"
                    | "str.encode" | "str.expandtabs" | "str.format" | "str.split"
                    | "str.rsplit" | "str.splitlines" => None,
                    _ => self.field_type(name),
                });
                if argument == "key" && (of.is_none() || key.is_none()) {
                    word.push_str("call");
                    let function = match (value.as_deref(), of) {
                        (Some("len"), Some("Text")) => Some("len"),
                        (Some("abs"), Some("Int" | "Float" | "Decimal")) => Some("abs"),
                        (Some("str.lower" | "str.upper"), _) => {
                            note = "; Unicode case conversion can order the rows differently in Python and SQL";
                            None
                        }
                        (Some("str.casefold"), _) => {
                            note = "; `str.casefold` turns `ß` into `ss`, but `lower` keeps it";
                            None
                        }
                        _ => {
                            note =
                                "; supply an expression for the key or name a field of the source";
                            None
                        }
                    };
                    operands.push(function.zip(first).map(|(f, x)| format!("{f}({x})")));
                } else {
                    operands.push(value.clone());
                }
                if argument == "default" {
                    operands.push(Some(name.to_owned()));
                }
                operands.extend(rest);
                let mut way = found(&word, &operands)?;
                way.text.push_str(note);
                Some(way)
            }
            "replace" => {
                let field = (self.before(callee.saturating_sub(1))).map(|(_, text)| text);
                let starts = |unit: &str, start: &str| {
                    of_name(unit).is_none_or(|(_, value)| value.as_deref() == Some(start))
                };
                // The start of a month has the parts below it at their start.
                let word = ["month", "day", "hour", "minute"]
                    .into_iter()
                    .find(|unit| of_name(unit).is_some())
                    .filter(|_| {
                        starts("month", "1")
                            && starts("day", "1")
                            && ["hour", "minute", "second", "microsecond"]
                                .iter()
                                .all(|unit| starts(unit, "0"))
                            && of_name("year").is_none()
                    })
                    .unwrap_or("part");
                let known = arguments.iter().all(|(name, _)| {
                    name.is_some_and(|name| {
                        [
                            "year",
                            "month",
                            "day",
                            "hour",
                            "minute",
                            "second",
                            "microsecond",
                        ]
                        .contains(&name)
                    })
                });
                known.then(|| found(&format!("replace {word}="), &[field]))?
            }
            name @ ("relativedelta" | "timedelta") => self.durations(callee, name, arguments),
            "quantiles" | "qcut" => {
                let count = index("n").or_else(|| index("q")).or_else(|| {
                    arguments
                        .get(1)
                        .filter(|(name, _)| name.is_none())
                        .map(|_| 1)
                });
                let first = arguments.first().filter(|(name, _)| name.is_none());
                let mut operands = vec![first.and_then(|(_, value)| value.clone())];
                if count.is_some() || arguments.len() > 1 {
                    operands.push(count.and_then(|index| arguments.get(index)?.1.clone()));
                }
                operands.extend(others(usize::from(first.is_some()), count));
                self.way(Kind::Call, "quantiles", &operands)
            }
            "merge_asof" => found("merge_asof on=", &[]),
            _ => None,
        }
    }

    /// The way of `day + relativedelta(months=1)` and `ts - timedelta(hours=1, minutes=30)`, with
    /// each argument and its sign.
    fn durations(
        &self,
        callee: usize,
        name: &str,
        arguments: &[(Option<&str>, Option<String>)],
    ) -> Option<SyntaxWay> {
        // The modules that stand before the name.
        let mut first = callee;
        while first >= self.start + 2 && self.word(first - 1) == "." && self.is_name(first - 2) {
            first -= 2;
        }
        let operator = (first.checked_sub(1)).map_or("", |index| self.word(index));
        let less = operator == "-";
        let field = (matches!(operator, "+" | "-"))
            .then(|| self.before(first - 1))
            .flatten()
            .map(|(_, text)| text);
        let of = field.as_deref().and_then(|name| self.field_type(name));
        let explain = || {
            Some(SyntaxWay {
                text: "for this offset, a Date moves by whole days or months. A Timestamp can move by \
                       smaller units too. Use an Int count within range"
                    .to_owned(),
                edit: None,
                whole: false,
            })
        };
        if !matches!(of, Some("Date" | "Timestamp" | "Instant")) {
            return explain();
        }
        let mut months = Vec::new();
        let mut parts = Vec::new();
        let mut days = None;
        let combine = of == Some("Date")
            && arguments.iter().any(|(unit, _)| *unit == Some("weeks"))
            && arguments.iter().any(|(unit, _)| *unit == Some("days"));
        for (index, (unit, value)) in arguments.iter().enumerate() {
            let Some(count) = value.as_deref() else {
                return explain();
            };
            if arguments[..index].iter().any(|(other, _)| unit == other) {
                return explain();
            }
            let unit = (*unit)?;
            let field = self.field_type(count.trim_start_matches('-')) == Some("Int");
            if matches!(unit, "years" | "months") {
                if name != "relativedelta" || of == Some("Instant") {
                    return explain();
                }
                let years = unit == "years";
                let amount = if field {
                    let sign = if less != count.starts_with('-') {
                        "-"
                    } else {
                        ""
                    };
                    let factor = if years { "12 * " } else { "" };
                    format!("{sign}{factor}{}", count.trim_start_matches('-'))
                } else {
                    let scale = if years { 12 } else { 1 };
                    let factor = if less { -scale } else { scale };
                    let Some(n) = count
                        .parse::<i64>()
                        .ok()
                        .and_then(|n| n.checked_mul(factor))
                    else {
                        return explain();
                    };
                    n.to_string()
                };
                months.push(amount);
                continue;
            }
            if of == Some("Date") && !matches!(unit, "weeks" | "days") {
                return explain();
            }
            // Date arithmetic takes one constructor, never a sum of Durations.
            if combine {
                let scale = if unit == "weeks" { 7 } else { 1 };
                let Some(total) = count
                    .parse::<i64>()
                    .ok()
                    .and_then(|n| n.checked_mul(scale))
                    .and_then(|n| n.checked_add(days.unwrap_or(0)))
                else {
                    return explain();
                };
                days = Some(total);
            } else if field && duration_scale(unit).is_some()
                || duration_literal(unit, count, of == Some("Date"))
            {
                parts.push(format!("{unit}({count})"));
            } else {
                return explain();
            }
        }
        if let Some(total) = days {
            if !duration_literal("days", &total.to_string(), true) {
                return explain();
            }
            parts.push(format!("days({total})"));
        }
        let found =
            |word: &str, operands: &[Option<String>]| self.way(Kind::Operator, word, operands);
        if months.is_empty() {
            let sum = parts.join(" + ");
            let sum = if parts.len() > 1 {
                format!("({sum})")
            } else {
                sum
            };
            return found(&format!("{name}="), &[Some(sum)]);
        }
        let count = match months.as_slice() {
            [count] => Some(count.clone()),
            // `years=1, months=2` are fourteen months.
            counts => (counts.iter())
                .map(|count| count.parse::<i64>().ok())
                .try_fold(0i64, |sum, count| sum.checked_add(count?))
                .map(|sum| sum.to_string()),
        };
        let Some(count) = count else { return explain() };
        if parts.is_empty() {
            let years = arguments.iter().all(|(unit, _)| *unit == Some("years"));
            let word = if years { "years" } else { "months" };
            return found(&format!("relativedelta {word}="), &[field, Some(count)]);
        }
        let operator = if less { " - " } else { " + " };
        let sum = format!(
            "add_months({}, {}){operator}{}",
            field.as_deref().unwrap_or("x"),
            count,
            parts.join(operator)
        );
        found("relativedelta=", &[Some(sum)])
    }

    /// A way for `rolling(3).sum()` stops before `.shift(2)` and any later calls.
    fn with_trailing_methods(&self, first: usize, mut way: SyntaxWay) -> SyntaxWay {
        match self.trailing_methods(first) {
            Some(rest) if !rest.is_empty() => way.text.push_str(&leaves_out(&rest)),
            Some(_) => {}
            None => {
                way.text.push_str("; the rest of the call is incomplete");
                way.whole = false;
            }
        }
        way
    }

    /// Only quote a complete method. A comma needs a preceding argument and a keyword
    /// needs a value, even where the suffix is outside the expression Pietto can parse.
    fn method_end(&self, open: usize) -> Option<usize> {
        if self.word(open) != "(" {
            return None;
        }
        let mut expected = vec![")"];
        for index in open + 1..=self.at + NEAR {
            let previous = self.word(index - 1);
            match self.word(index) {
                "" => return None,
                "(" => expected.push(")"),
                "[" => expected.push("]"),
                "{" => expected.push("}"),
                "," if matches!(previous, "(" | "[" | "{" | "," | "=") => return None,
                close @ (")" | "]" | "}") => {
                    if expected.pop()? != close
                        || matches!(previous, "=" | "." | "+" | "-" | "*" | "/")
                    {
                        return None;
                    }
                    if expected.is_empty() {
                        return Some(index);
                    }
                }
                _ => {}
            }
        }
        None
    }

    fn trailing_methods(&self, mut first: usize) -> Option<Vec<Option<String>>> {
        let mut rest = Vec::new();
        let mut open = self.at + 2;
        loop {
            let mut close = self.method_end(open)?;
            if open != self.at + 2 {
                rest.push(Some(self.source(open - 1, close + 1)?));
            }
            // Cross only parentheses around the chain itself. In `f(x.sum()).round()`,
            // the last method belongs to f's result.
            while self.word(close + 1) == ")" {
                if first <= self.start || self.word(first - 1) != "(" {
                    self.opening(close + 1)?;
                    return Some(rest);
                }
                first -= 1;
                if first > self.start {
                    let before = self.word(first - 1);
                    let previous = first.checked_sub(2).map(|index| self.word(index));
                    let clause = match before {
                        "distinct" => previous == Some("select"),
                        "by" => matches!(previous, Some("order" | "group" | "partition")),
                        "return" => previous == Some(":") || first == self.start + 1,
                        "having" | "qualify" | "satisfying" => first == self.start + 1,
                        _ => false,
                    };
                    let function = self.tokens.get(first - 1).is_some_and(|token| {
                        p::RULE_FIRST[p::RULE_identifier].contains(&token.token_type)
                    });
                    if !clause && (function || matches!(before, ")" | "]")) {
                        return Some(rest);
                    }
                }
                close += 1;
                if close - self.at > NEAR {
                    return None;
                }
            }
            match self.word(close + 1) {
                "." if self.is_name(close + 2) && self.word(close + 3) == "(" => {
                    open = close + 3;
                }
                "." | "[" | "(" => return None,
                _ => return Some(rest),
            }
        }
    }

    /// The method at the error, which follows a call or a text.
    fn behind(&self) -> Option<SyntaxWay> {
        let called = |word: &str, operands: &[Option<String>]| self.way(Kind::Call, word, operands);
        let last = self.at.checked_sub(1).filter(|&last| last >= self.start)?;
        let method = self.word(self.at + 1);
        if self.is_type(last, p::STRING) {
            let way = match method {
                "join" => {
                    let open = self.at + 2;
                    let glue = self.literal_text(last)?.to_owned();
                    if self.word(open + 1) != "[" {
                        let field = self.after(open + 1).map(|(_, text)| text);
                        let mut operands = vec![Some(glue), field];
                        operands.extend(self.remaining(open, 1));
                        return Some(self.with_trailing_methods(last, called("join", &operands)?));
                    }
                    let items = self
                        .closing(open + 1)
                        .and_then(|close| self.items(open + 1, close))
                        .filter(|items| items.len() >= 2 && items.iter().all(|x| self.is_text(x)));
                    let constant = items
                        .as_ref()
                        .is_some_and(|items| items.iter().all(|x| x.starts_with(['"', '\''])));
                    let items = items.map(|items| items.join(&format!(", {glue}, ")));
                    let mut operands = vec![items];
                    operands.extend(self.remaining(open, 1));
                    let mut way = self.way(Kind::Operator, "join list", &operands)?;
                    if constant {
                        way.text.push_str(" (not on DuckDB)");
                    }
                    Some(way)
                }
                "format" => self.way(Kind::Operator, "f\"\"", &[]),
                _ => None,
            }?;
            return Some(self.with_trailing_methods(last, way));
        }
        if self.word(last) != ")" {
            return None;
        }
        let open = self.opening(last)?;
        let callee = open.checked_sub(1).filter(|&index| self.is_name(index))?;
        let receiver = (callee > self.start && self.word(callee - 1) == ".")
            .then(|| self.before(callee - 1))
            .flatten();
        let first = receiver.as_ref().map_or(callee, |(first, _)| *first);
        let receiver = receiver.map(|(_, text)| text);
        let way = match (self.word(callee), method) {
            ("rolling", _) => {
                let args = self.arguments(open, last, true);
                let count = args
                    .first()
                    .filter(|(name, _)| name.is_none())
                    .and_then(|(_, width)| width.as_ref()?.parse::<u32>().ok())
                    .and_then(|count| count.checked_sub(1))
                    .map(|count| count.to_string());
                let mut operands = vec![receiver, count];
                let word = match method {
                    "mean" => "rolling mean",
                    "sum" => "rolling sum",
                    "min" | "max" | "count" => {
                        operands.push(Some(method.to_owned()));
                        "rolling"
                    }
                    _ => "rolling other",
                };
                operands.extend(args.iter().skip(1).map(argument_text));
                operands.extend(self.remaining(self.at + 2, 0));
                called(word, &operands)
            }
            // The when/then row already includes otherwise.
            ("when", "then") => return called("when", &[]),
            ("isocalendar", _) => {
                let mut operands = vec![receiver];
                operands.extend(self.remaining(open, 0));
                operands.extend(self.remaining(self.at + 2, 0));
                let way = called("isocalendar", &operands);
                // The week in `day.isocalendar().week` is a property.
                if self.word(self.at + 2) != "(" {
                    return way;
                }
                way
            }
            (_, "over") => {
                let call = receiver.is_none().then(|| self.source(callee, last + 1))?;
                let open = self.at + 2;
                let keys = self.closing(open).and_then(|close| self.items(open, close));
                let keys = keys.map(|keys| keys.join(", ").replace('"', ""));
                called("over", &[call, keys])
            }
            _ => None,
        }?;
        Some(self.with_trailing_methods(first, way))
    }

    fn operator(&self) -> Option<SyntaxWay> {
        let found =
            |word: &str, operands: &[Option<String>]| self.way(Kind::Operator, word, operands);
        if self.wants_else {
            let near = self.start.max(self.at.saturating_sub(NEAR));
            // Not the `if` of a value inside its test, as in `1 if round(2 if x else 3) > 1`.
            let mut depth = 0usize;
            let test = (near..self.at).rev().find(|&index| {
                match self.word(index) {
                    ")" => depth += 1,
                    "(" => depth = depth.saturating_sub(1),
                    "if" => return depth == 0,
                    _ => {}
                }
                false
            });
            let value = test
                .and_then(|test| self.before(test))
                .filter(|&(first, _)| {
                    first == self.start || matches!(self.word(first - 1), "=" | "(" | ",")
                });
            let own = value.and_then(|(first, _)| self.source(first, self.at));
            return found("if without else", &[own]);
        }
        let here = self.here();
        let twice = here == self.back(1) && self.touches(self.at);
        let before = self.at.checked_sub(1).filter(|&index| index >= self.start);
        let behind_value = before.is_some_and(|index| self.ends_value(index));
        // SQL writes the two in any case.
        let truth = ["True", "False"]
            .into_iter()
            .find(|truth| truth.eq_ignore_ascii_case(here))
            .filter(|_| self.back(1) == "is" || self.back(2) == "is");
        let (word, left) = match here {
            "/" if twice => ("//", 1),
            "*" if twice => ("**", 1),
            "<" if twice => ("<<", 1),
            ">" if twice => (">>", 1),
            "|" if self.word(self.at + 1) == "|" || self.back(1) == "|" => return None,
            // PostgreSQL's `t ~ "^a"` and `t ~~ "a%"`, each also behind a `!`; `~b` negates.
            "~" | "!" if behind_value => (self.pattern()?, 0),
            "&" | "|" | "~" | "^" => (here, 0),
            ":" if self.word(self.at + 1) == "=" && self.touches(self.at + 1) => (":=", 0),
            "=" if self.back(1) == ":" && self.touches(self.at) => (":=", 1),
            _ if let Some(truth) = truth => {
                let negated = self.back(1) == "not";
                let end = self.at - 1 - usize::from(negated);
                let field = self.sum_before(end);
                let word = format!("is {}{truth}", if negated { "not " } else { "" });
                // What an operator or a sign stands before is a number.
                let of = match self.operand(end) {
                    Some((first, _))
                        if first > self.start
                            && matches!(self.word(first - 1), "+" | "-" | "*" | "/" | "%") =>
                    {
                        Some("Int")
                    }
                    _ => (self.before(end)).and_then(|(_, name)| self.declared_type(&name)),
                };
                let row = row_of(Kind::Operator, &word, of.unwrap_or_default(), 1)?;
                let operands = [field.clone().map(|(_, text)| text)];
                // Python's `b is True` tests a Bool, and SQL's `n IS TRUE` a number too, so there an
                // edit needs the type. One that the file does not declare can be any.
                let of_bool = of.map_or(here == truth, |of| of == "Bool");
                // The code of the row, not of the text: an operand may hold a backtick.
                let edit = field
                    .filter(|_| row.of.is_empty() && of_bool)
                    .zip(row.text.split('`').nth(3))
                    .map(|((first, _), code)| {
                        (first, self.at, filled(row.kind, code, &operands, &[]).0)
                    });
                let (text, _, whole) = filled(row.kind, row.text, &operands, &[]);
                return Some(SyntaxWay { text, edit, whole });
            }
            _ if self.back(1) == "is" && self.literal_text(self.at).is_some() => {
                let field = self.sum_before(self.at - 1).map(|(_, text)| text);
                let value = self.after(self.at).map(|(_, text)| text);
                return found("is value", &[field, value]);
            }
            _ => return None,
        };
        let left = self.before(self.at - left);
        // `<<`, `>>` and `&` read a whole sum, which their way does not repeat.
        let summed = left.as_ref().is_some_and(|&(first, _)| self.in_sum(first));
        let signs = word.strip_suffix(" pattern").map_or(1, str::len);
        let right = self.after(self.at + signs);
        let whole = |text: Option<&(usize, String)>| {
            (text.map(|(_, text)| text.clone())).filter(|text| !text.contains(['"', '\'']))
        };
        let (one, two) = (whole(left.as_ref()), whole(right.as_ref()));
        match word {
            "//" => {
                let both = one
                    .zip(two)
                    .filter(|(_, two)| !two.contains('.') || self.is_name(self.at + 1));
                let edit =
                    left.zip(right)
                        .zip(both.clone())
                        .map(|(((first, _), (last, _)), (a, b))| {
                            (
                                first,
                                last,
                                format!("({a} - ({a} % {b} + {b}) % {b}) / {b}"),
                            )
                        });
                let (one, two) = both.unzip();
                let text = way(Kind::Operator, word, "", &[one, two])?.text;
                Some(SyntaxWay {
                    text,
                    edit,
                    whole: true,
                })
            }
            "**" => {
                let one = one.filter(|_| self.is_name(self.at - 2));
                let power = one.as_deref().zip(right.as_ref());
                let Some(code) = power.and_then(|(one, (_, power))| product(one, power)) else {
                    return found(word, &[one]);
                };
                let edit =
                    (left.zip(right)).map(|((first, _), (last, _))| (first, last, code.clone()));
                let text = way(Kind::Operator, "** product", "", &[Some(code)])?.text;
                Some(SyntaxWay {
                    text,
                    edit,
                    whole: true,
                })
            }
            "~ pattern" | "!~ pattern" | "~~ pattern" | "!~~ pattern" => {
                let text = |operand: Option<(usize, String)>| operand.map(|(_, text)| text);
                found(word, &[text(left), text(right)])
            }
            "<<" | ">>" => {
                // `1 << 2 + 1` shifts by 3.
                let more = matches!(self.word(self.at + 2), "+" | "-" | "*" | "/" | "%");
                let power = two
                    .filter(|_| !more)
                    .and_then(|two| two.parse::<u32>().ok())
                    .filter(|two| *two < 63)
                    .map(|two| (1i64 << two).to_string());
                found(word, &[one.filter(|_| !summed), power])
            }
            _ => found(word, &[one.filter(|_| !summed)]),
        }
    }
}
