//! What a view may call on MySQL. The server has no catalog of its own functions, so these lists name
//! them. MySQL prints its own as a bare word and a stored one in backquotes, and no loadable function
//! takes the name of one of its own.
#![cfg_attr(
    not(test),
    deny(clippy::panic, clippy::unwrap_used, clippy::expect_used)
)]

use std::sync::Arc;

use crate::_project::project_mysql_view_source::{Node, Token, ViewDefinition};
use crate::_project::project_mysql_view_source_verification::ViewTraits;
/// Why MySQL reads a view more than once.
pub enum Again {
    Statement(usize),
    Pages,
    Check,
}

// The functions that answer from their arguments and the session's settings that each attempt checks.

/// Those of them that are NULL when any one of their arguments is, as 8.4.13 was seen to answer.
const STRICT: &[&str] = &[
    "abs",
    "acos",
    "addtime",
    "ascii",
    "asin",
    "atan",
    "atan2",
    "bin",
    "bin_to_uuid",
    "bit_count",
    "bit_length",
    "ceil",
    "ceiling",
    "char_length",
    "character_length",
    "concat",
    "conv",
    "convert_tz",
    "cos",
    "cot",
    "crc32",
    "date",
    "date_format",
    "datediff",
    "day",
    "dayname",
    "dayofmonth",
    "dayofweek",
    "dayofyear",
    "degrees",
    "exp",
    "export_set",
    "find_in_set",
    "floor",
    "from_base64",
    "from_days",
    "from_unixtime",
    "greatest",
    "hex",
    "hour",
    "inet6_aton",
    "inet6_ntoa",
    "inet_aton",
    "inet_ntoa",
    "insert",
    "instr",
    "is_uuid",
    "json_contains",
    "json_contains_path",
    "json_depth",
    "json_extract",
    "json_keys",
    "json_length",
    "json_merge_patch",
    "json_merge_preserve",
    "json_overlaps",
    "json_pretty",
    "json_quote",
    "json_remove",
    "json_search",
    "json_type",
    "json_unquote",
    "json_valid",
    "last_day",
    "lcase",
    "least",
    "left",
    "length",
    "ln",
    "locate",
    "log",
    "log10",
    "log2",
    "lower",
    "lpad",
    "ltrim",
    "makedate",
    "maketime",
    "md5",
    "microsecond",
    "minute",
    "mod",
    "month",
    "monthname",
    "oct",
    "octet_length",
    "ord",
    "period_add",
    "period_diff",
    "position",
    "pow",
    "power",
    "quarter",
    "radians",
    "regexp_instr",
    "regexp_like",
    "regexp_replace",
    "regexp_substr",
    "repeat",
    "replace",
    "reverse",
    "right",
    "round",
    "rpad",
    "rtrim",
    "sec_to_time",
    "second",
    "sha",
    "sha1",
    "sha2",
    "sign",
    "sin",
    "soundex",
    "space",
    "sqrt",
    "str_to_date",
    "strcmp",
    "substr",
    "substring",
    "substring_index",
    "subtime",
    "tan",
    "time",
    "time_format",
    "time_to_sec",
    "timediff",
    "timestamp",
    "timestampadd",
    "timestampdiff",
    "to_base64",
    "to_days",
    "to_seconds",
    "trim",
    "truncate",
    "ucase",
    "unhex",
    "unix_timestamp",
    "upper",
    "uuid_to_bin",
    "weekday",
    "weekofyear",
    "year",
];

/// The others.
const LENIENT: &[&str] = &[
    "any_value",
    "avg",
    "bit_and",
    "bit_or",
    "bit_xor",
    "char",
    "coalesce",
    "concat_ws",
    "count",
    "cume_dist",
    "curdate",
    "current_date",
    "current_time",
    "current_timestamp",
    "current_user",
    "curtime",
    "dense_rank",
    "elt",
    "field",
    "first_value",
    "format",
    "group_concat",
    "if",
    "ifnull",
    "interval",
    "isnull",
    "json_array",
    "json_array_append",
    "json_array_insert",
    "json_arrayagg",
    "json_insert",
    "json_object",
    "json_objectagg",
    "json_replace",
    "json_set",
    "lag",
    "last_value",
    "lead",
    "localtime",
    "localtimestamp",
    "make_set",
    "max",
    "min",
    "now",
    "nth_value",
    "ntile",
    "nullif",
    "percent_rank",
    "pi",
    "quote",
    "rank",
    "row_number",
    "std",
    "stddev",
    "stddev_pop",
    "stddev_samp",
    "sum",
    "utc_date",
    "utc_time",
    "utc_timestamp",
    "var_pop",
    "var_samp",
    "variance",
    "week",
    "yearweek",
];

/// Those of the others that are NULL when their first argument is.
const BY_FIRST: &[&str] = &[
    "elt",
    "format",
    "json_array_append",
    "json_array_insert",
    "json_insert",
    "json_replace",
    "json_set",
    "nullif",
    "week",
    "yearweek",
];

/// Those that may give another value at each call.
const VOLATILE: &[&str] = &["rand", "random_bytes", "sysdate", "uuid", "uuid_short"];

/// Those that read or change the server or the session, and no row.
const SERVER: &[&str] = &[
    "benchmark",
    "connection_id",
    "current_role",
    "database",
    "found_rows",
    "get_lock",
    "icu_version",
    "is_free_lock",
    "is_used_lock",
    "last_insert_id",
    "load_file",
    "release_all_locks",
    "release_lock",
    "roles_graphml",
    "row_count",
    "schema",
    "session_user",
    "sleep",
    "source_pos_wait",
    "system_user",
    "user",
    "version",
    "wait_for_executed_gtid_set",
];

const AGGREGATES: &[&str] = &[
    "avg",
    "bit_and",
    "bit_or",
    "bit_xor",
    "count",
    "group_concat",
    "json_arrayagg",
    "json_objectagg",
    "max",
    "min",
    "std",
    "stddev",
    "stddev_pop",
    "stddev_samp",
    "sum",
    "var_pop",
    "var_samp",
    "variance",
];
/// The aggregates that the order of their rows cannot change over numbers without a fraction of a
/// `DOUBLE`, and of these those that it cannot change over any.
const STEADY: &[&str] = &[
    "avg", "bit_and", "bit_or", "bit_xor", "count", "max", "min", "sum",
];
const STEADY_OVER_ANY: &[&str] = &["bit_and", "bit_or", "bit_xor", "count"];
/// The functions that make a `DOUBLE` from another number.
const DOUBLES: &[&str] = &[
    "acos",
    "asin",
    "atan",
    "atan2",
    "cos",
    "cot",
    "cume_dist",
    "degrees",
    "exp",
    "ln",
    "log",
    "log10",
    "log2",
    "percent_rank",
    "pi",
    "pow",
    "power",
    "radians",
    "sin",
    "sqrt",
    "tan",
];

/// Those that give the time of the statement.
const CLOCK: &[&str] = &[
    "curdate",
    "current_date",
    "current_time",
    "current_timestamp",
    "curtime",
    "localtime",
    "localtimestamp",
    "now",
    "utc_date",
    "utc_time",
    "utc_timestamp",
];

/// Why the route reads no view with a call.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Reason {
    /// A stored function, whose name stands in backquotes.
    Foreign,
    Volatile,
    Server,
    /// Another statement gets another time, and this one reads the view in more than one.
    Later(&'static str),
    /// No list here has it.
    Unknown,
}

fn has(names: &[&str], name: &str) -> bool {
    names.iter().any(|known| known.eq_ignore_ascii_case(name))
}

/// Why no view may call MySQL's own function `name`, or `None`.
#[must_use]
pub fn refused(name: &str) -> Option<Reason> {
    if has(VOLATILE, name) {
        Some(Reason::Volatile)
    } else if has(SERVER, name) {
        Some(Reason::Server)
    } else {
        (!has(STRICT, name) && !has(LENIENT, name)).then_some(Reason::Unknown)
    }
}

/// Whether MySQL's own function `name` may give a value where the arguments give `nulls`.
#[must_use]
pub fn gives_value(name: &str, nulls: &[bool]) -> bool {
    !(has(STRICT, name) && nulls.contains(&true)
        || has(BY_FIRST, name) && nulls.first() == Some(&true))
}

#[must_use]
pub fn is_aggregate(name: &str) -> bool {
    has(AGGREGATES, name)
}

/// Whether the order of its rows may change what the aggregate `name` gives, over numbers that are all
/// `exact`.
#[must_use]
pub fn follows_order(name: &str, exact: bool) -> bool {
    // ANY_VALUE permits an arbitrary representative but does not itself group the rows.
    name.eq_ignore_ascii_case("any_value")
        || is_aggregate(name) && !has(if exact { STEADY } else { STEADY_OVER_ANY }, name)
}

/// Whether the function `name` with so many `arguments` gives the time of the statement.
#[must_use]
pub fn reads_clock(name: &str, arguments: usize) -> bool {
    has(CLOCK, name) || name.eq_ignore_ascii_case("unix_timestamp") && arguments == 0
}

/// Whether two equal values of the function `name` may differ, or their sum may follow its order, over
/// `uneven` values: those of a `DOUBLE` and of JSON do over any.
#[must_use]
pub fn is_uneven(name: &str, uneven: bool) -> bool {
    has(DOUBLES, name)
        || name.to_ascii_lowercase().starts_with("json_")
        || uneven && !has(STEADY_OVER_ANY, name)
}

/// Whether two texts are equal in `collation` only where their bytes are; `utf8mb4_bin` ignores the
/// spaces at the end.
#[must_use]
pub fn by_bytes(collation: &str) -> bool {
    matches!(collation, "utf8mb4_0900_bin" | "binary")
}

/// How the letters stand in a text that MySQL makes of another value, such as `dayname(d)`. It has the
/// collation of the session that reads the view, not of the one that made it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Spelling {
    Upper,
    Lower,
    /// `Monday`
    Title,
    /// Numeric and punctuation-only formats still compare differently under PAD SPACE.
    Digits,
    /// Only ASCII digits, without separators.
    Numerals,
    /// Zeroes mark digits. Every other byte is a fixed separator.
    Fixed(Arc<str>),
    /// ASCII letters whose positions are unknown, e.g. a substring of a name.
    Ascii,
    Mixed,
}

/// A cut can turn a space between words into trailing padding. Aliases preserve both facts.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum Spaces {
    None,
    Interior,
    Trailing,
}

impl Spaces {
    fn of(text: &str) -> Self {
        if text.ends_with(' ') {
            Self::Trailing
        } else if text.contains(' ') {
            Self::Interior
        } else {
            Self::None
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Generated {
    pub form: Spelling,
    spaces: Spaces,
}

/// Which spellings a literal expression can accompany, and whether its result
/// can end with a space. A name can stand for such an expression in HAVING or
/// in another query. Record the facts once, without expanding its definition
/// at every use. Fixed layouts have the same letter rules as Numerals.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct Literals([Option<Spaces>; 5]);

impl Literals {
    const FORMS: [Spelling; 5] = [
        Spelling::Title,
        Spelling::Upper,
        Spelling::Lower,
        Spelling::Digits,
        Spelling::Numerals,
    ];

    pub(super) fn text(text: &str, cut: bool) -> Self {
        let spaces = Spaces::of(text);
        let letters = if cut {
            text.trim_end_matches(' ')
        } else {
            text
        };
        Self(Self::FORMS.map(|form| form.fits(letters).then_some(spaces)))
    }

    pub(super) fn common(self, other: Self) -> Self {
        Self(std::array::from_fn(|i| Some(self.0[i]?.max(other.0[i]?))))
    }

    pub(super) fn through(self, name: &str) -> Self {
        Self(std::array::from_fn(|i| {
            let form = Self::FORMS[i].clone();
            let result = transformed(
                name,
                Generated {
                    form,
                    spaces: self.0[i]?,
                },
            )?;
            (result.form == Self::FORMS[i]).then_some(result.spaces)
        }))
    }

    pub(super) fn beside(self, mut of: Generated) -> Generated {
        let form = if matches!(of.form, Spelling::Fixed(_)) {
            &Spelling::Numerals
        } else {
            &of.form
        };
        let Some(spaces) = Self::FORMS
            .iter()
            .position(|f| f == form)
            .and_then(|i| self.0[i])
        else {
            return Generated::MIXED;
        };
        of.spaces = of.spaces.max(spaces);
        of
    }
}

impl Generated {
    pub fn plain(form: Spelling) -> Self {
        Self {
            form,
            spaces: Spaces::None,
        }
    }

    pub const MIXED: Self = Self {
        form: Spelling::Mixed,
        spaces: Spaces::None,
    };

    pub fn common(&self, other: &Self) -> Self {
        Self {
            form: self.form.common(&other.form),
            spaces: self.spaces.max(other.spaces),
        }
    }

    pub fn with_text(mut self, text: &str) -> Self {
        self.spaces = self.spaces.max(Spaces::of(text));
        self
    }

    pub fn cut(mut self) -> Self {
        if self.spaces == Spaces::Interior {
            self.spaces = Spaces::Trailing;
        }
        self
    }

    #[must_use]
    pub fn depends_on_reader(&self, collation: &str) -> bool {
        !by_bytes(collation)
            && (matches!(self.form, Spelling::Mixed | Spelling::Ascii)
                || self.spaces == Spaces::Trailing
                    && !matches!(
                        collation,
                        "utf8mb4_0900_ai_ci" | "utf8mb4_0900_as_ci" | "utf8mb4_0900_as_cs"
                    ))
    }
}

impl Spelling {
    /// Two numeric formats can agree on case without agreeing on digit positions.
    pub fn common(&self, other: &Self) -> Self {
        let digits = |s: &Self| matches!(s, Self::Fixed(_) | Self::Numerals | Self::Digits);
        if self == other {
            self.clone()
        } else if digits(self) && digits(other) {
            Self::Digits
        } else {
            Self::Mixed
        }
    }

    /// To order two generated strings, the first differing bytes must be digits.
    #[must_use]
    pub fn orders(&self, text: &str) -> bool {
        match self {
            Self::Numerals => !text.is_empty() && text.bytes().all(|b| b.is_ascii_digit()),
            Self::Fixed(shape) => {
                shape.len() == text.len()
                    && shape.bytes().zip(text.bytes()).all(|(slot, b)| {
                        if slot == b'0' {
                            b.is_ascii_digit()
                        } else {
                            slot == b
                        }
                    })
            }
            _ => false,
        }
    }

    /// Whether the letters of `text` stand so too: each collation then finds the same values equal to it.
    #[must_use]
    pub fn fits(&self, text: &str) -> bool {
        if text.ends_with(' ') || !text.is_ascii() {
            return false;
        }
        let mut inside = false;
        text.chars().all(|c| {
            let first = !std::mem::replace(&mut inside, c.is_alphabetic());
            let upper = match self {
                Self::Upper => true,
                Self::Lower => false,
                Self::Title => first,
                Self::Digits | Self::Numerals | Self::Fixed(_) | Self::Mixed | Self::Ascii => {
                    return !c.is_alphabetic();
                }
            };
            !c.is_alphabetic() || c.is_ascii_uppercase() == upper
        })
    }
}

/// Keep the exact layout only for fixed-width numeric directives. In particular
/// a TIME hour can have a sign or three digits.
fn numeric_format(format: &str) -> Spelling {
    let mut chars = format.chars();
    let mut shape = String::new();
    while let Some(c) = chars.next() {
        if c == '%' {
            shape.push_str(match chars.next() {
                Some('Y') => "0000",
                Some('m' | 'd' | 'i' | 's' | 'S' | 'y') => "00",
                Some('j') => "000",
                Some('f') => "000000",
                _ => return Spelling::Digits,
            });
        } else if c.is_ascii_digit() {
            shape.push('0');
        } else if matches!(c, '-' | '/' | ':' | '.' | ' ') {
            shape.push(c);
        } else {
            return Spelling::Digits;
        }
    }
    Spelling::Fixed(shape.into())
}

/// The positions of spaces in a fixed-width date or clock. A TIME may
/// carry a sign, so its clock is not evidence for the same positions.
pub fn cut_layout<'a>(name: &str, format: &str, form: &'a Spelling) -> Option<(&'a str, Spelling)> {
    if !has(&["date_format", "from_unixtime"], name) {
        return None;
    }
    match form {
        Spelling::Fixed(shape) => Some((shape, Spelling::Digits)),
        Spelling::Upper if matches!(format, "%r" | "%h:%i:%s %p") => {
            Some(("00:00:00 AM", Spelling::Upper))
        }
        _ => None,
    }
}

/// The spelling of what MySQL's own function `name` makes of so many `arguments`, the second of which is
/// the text `format` if it is one; `None` for a function that makes no such text, or no letters.
#[must_use]
pub fn generated(
    name: &str,
    arguments: usize,
    format: Option<&str>,
    english_names: bool,
) -> Option<Generated> {
    let mut spaces = Spaces::None;
    let form = match name.to_ascii_lowercase().as_str() {
        "conv" | "hex" => Some(Spelling::Upper),
        "bin_to_uuid" | "inet6_ntoa" | "md5" | "sha" | "sha1" | "sha2" => Some(Spelling::Lower),
        "dayname" | "monthname" => Some(if english_names {
            Spelling::Title
        } else {
            Spelling::Mixed
        }),
        "to_base64" | "space" => Some(Spelling::Mixed),
        "bin" | "oct" => Some(Spelling::Numerals),
        "inet_ntoa" | "format" => Some(Spelling::Digits),
        "date_format" | "time_format" | "from_unixtime" if arguments == 2 => {
            let Some(format) = format else {
                return Some(Generated::MIXED);
            };

            let (mut names, mut upper, mut lower) = (false, false, false);
            spaces = Spaces::of(format);
            let mut chars = format.chars();
            let mut after_name = false;
            while let Some(c) = chars.next() {
                match (c, if c == '%' { chars.next() } else { None }) {
                    (_, Some('M' | 'W' | 'a' | 'b')) => {
                        if after_name || !english_names {
                            return Some(Generated::MIXED);
                        }
                        names = true;
                        after_name = true;
                        continue;
                    }
                    (_, Some('p')) => upper = true,
                    // %r supplies a space before AM or PM even if the format has none.
                    (_, Some('r')) => {
                        upper = true;
                        spaces = spaces.max(Spaces::Interior);
                    }
                    // `1st`
                    (_, Some('D')) => lower = true,
                    (_, Some(c)) if "%cdefHhIijklmSsTUuVvwxXYy".contains(c) => {}
                    (_, Some(_)) => return Some(Generated::MIXED),
                    (c, None) if c.is_ascii() => {
                        upper |= c.is_ascii_uppercase();
                        lower |= c.is_ascii_lowercase();
                    }
                    _ => return Some(Generated::MIXED),
                }
                after_name = false;
            }
            match (names, upper, lower) {
                (false, false, false) => Some(numeric_format(format)),
                (true, false, false) => Some(Spelling::Title),
                (false, true, false) => Some(Spelling::Upper),
                (false, false, true) => Some(Spelling::Lower),
                _ => Some(Spelling::Mixed),
            }
        }
        _ => None,
    }?;
    Some(Generated { form, spaces })
}

/// The functions that compare their arguments.
const COMPARES: &[&str] = &[
    "field",
    "find_in_set",
    "greatest",
    "instr",
    "least",
    "locate",
    "nullif",
    "position",
    "regexp_instr",
    "regexp_like",
    "regexp_replace",
    "regexp_substr",
    "strcmp",
];

#[must_use]
pub fn compares(name: &str) -> bool {
    has(COMPARES, name)
}

/// The spelling of what the function `name` gives where its arguments have the spelling `of`.
#[must_use]
fn respelled(name: &str, of: Spelling) -> Option<Spelling> {
    /// Those that give one of their arguments, or its beginning.
    const KEEP: &[&str] = &[
        "any_value",
        "coalesce",
        "elt",
        "first_value",
        "greatest",
        "if",
        "ifnull",
        "lag",
        "last_value",
        "lead",
        "least",
        "left",
        "max",
        "min",
        "nth_value",
        "nullif",
    ];
    match name.to_ascii_lowercase().as_str() {
        // Its text has a collation of its own.
        json if json.starts_with("json_") => None,
        _ if of == Spelling::Mixed => Some(Spelling::Mixed),
        "soundex" => Some(Spelling::Upper),
        "lcase" | "lower" | "ucase" | "upper" => Some(if has(&["lcase", "lower"], name) {
            Spelling::Lower
        } else {
            Spelling::Upper
        }),
        "substr" | "substring" | "substring_index" | "reverse" if of == Spelling::Title => {
            Some(Spelling::Ascii)
        }
        "if" | "ifnull" | "coalesce" => Some(of),
        // Functions can truncate, repeat or rearrange the digits.
        _ if matches!(of, Spelling::Fixed(_) | Spelling::Numerals) => Some(Spelling::Digits),
        _ if of == Spelling::Title && !has(KEEP, name) => Some(Spelling::Mixed),
        _ => Some(of),
    }
}

/// Truncation and replacement can expose a space even after a case conversion.
pub fn transformed(name: &str, mut of: Generated) -> Option<Generated> {
    of.form = respelled(name, of.form)?;
    Some(
        if has(
            &[
                "left",
                "substr",
                "substring",
                "substring_index",
                "reverse",
                "trim",
                "replace",
                "insert",
                "lpad",
                "rpad",
                "group_concat",
            ],
            name,
        ) {
            of.cut()
        } else {
            of
        },
    )
}

/// The name of the function that `node`, a call, calls, and whether it is MySQL's own.
#[must_use]
pub fn called(tokens: &[Token], node: &Node) -> Option<(String, bool)> {
    let name = node.children.first().filter(|_| node.rule == "call")?;
    let part = tokens.get(usize::try_from(name.start).ok()?..usize::try_from(name.end).ok()?)?;
    let own = part.len() == 1 && part[0].kind == "word";
    Some((part.iter().map(|t| t.value.as_str()).collect(), own))
}

/// The first call of `view` that the route does not admit, and why.
#[must_use]
pub fn refused_call(view: &ViewDefinition, tokens: &[Token]) -> Option<(String, Reason)> {
    let mut pending = vec![(&view.tree, false)];
    while let Some((node, condition)) = pending.pop() {
        if let Some((name, own)) = called(tokens, node) {
            let why = if !own {
                Some(Reason::Foreign)
            } else if !condition && name.eq_ignore_ascii_case("current_user") {
                Some(Reason::Server)
            } else {
                refused(&name)
            };
            if let Some(why) = why {
                return Some((name, why));
            }
        }
        // CURRENT_USER() may filter rows under the view's security path. A SELECT
        // inside a predicate has its own output, even if the reader never selects it.
        for (index, child) in node.children.iter().enumerate().rev() {
            let filter = match node.rule.as_str() {
                "where" | "having" => true,
                "join" => index >= 2,
                "select" | "result" => false,
                _ => condition,
            };
            pending.push((child, filter));
        }
    }
    None
}

/// What the error says of a call in the view `namespace`.`name`.
#[must_use]
pub fn call_explanation((namespace, name): &(String, String), called: &str, why: Reason) -> String {
    let calls = format!("view {namespace}.{name} calls {called}()");
    match why {
        Reason::Foreign => format!(
            "{calls}, which is not MySQL's own, so Pietto cannot tell what it does: read the tables \
             below the view, or write the calculation in Pietto"
        ),
        Reason::Volatile => format!(
            "{calls}, which may give another value at each call: read the tables below the view, or \
             store its rows in a table"
        ),
        Reason::Server => format!(
            "{calls}, which reads the server and not the rows of the view: read the tables below the \
             view"
        ),
        Reason::Later(reader) => format!(
            "{calls}, which gives another value for each statement, and {reader} reads the view in more \
             than one: read the tables below the view, or store its rows in a table"
        ),
        Reason::Unknown => format!(
            "{calls}, which is not among the functions that this release reads in a view: read the \
             tables below the view, or store its rows in a table"
        ),
    }
}

/// What the error says of a view with a form that the reader does not know; `at` is the word where it
/// stops.
#[must_use]
pub fn form_explanation((namespace, name): &(String, String), at: Option<&str>) -> String {
    let form = at.map(|word| format!(", at {word}")).unwrap_or_default();
    format!(
        "view {namespace}.{name} holds a form that this release does not read{form}: read the tables \
         below the view"
    )
}

/// What the error says of a view that MySQL itself cannot read.
#[must_use]
pub fn gone_explanation((namespace, name): &(String, String)) -> String {
    format!(
        "MySQL cannot open view {namespace}.{name}: a table, a column or a function that it reads is \
         gone, its definer may not use one, or it compares two texts whose collations do not mix in the \
         route's session. Read it after SET NAMES utf8mb4 COLLATE utf8mb4_0900_bin to see which"
    )
}

/// How the statement `sql` of the emitter reads one relation.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Reads {
    pub times: usize,
    /// Whether an outer JOIN may find no row of one of them.
    pub unpartnered: bool,
}

/// How MySQL reads the relation that `quoted` is in the statement `sql` of the emitter. MySQL merges a
/// common table expression into each of its readers, and so reads the relation once for each, unless it
/// stores the rows of that expression.
#[must_use]
pub fn reads(sql: &str, quoted: &str) -> Reads {
    let pieces = pieces(sql);
    // How each expression is read; the last piece is the statement's own SELECT.
    let mut of = vec![Reads::default(); pieces.len()];
    let mut found = Reads::default();
    for at in (0..pieces.len()).rev() {
        let (_, body) = pieces[at];
        let mut read = of[at];
        if at + 1 == pieces.len() {
            read.times = 1;
        } else if read.times > 0 && stores(body) {
            read = Reads {
                times: 1,
                unpartnered: false,
            };
        }
        if read.times == 0 {
            continue;
        }
        let names = pieces[..at].iter().map(|(name, _)| *name);
        for (into, name) in (of.iter_mut().zip(names)).chain([(&mut found, quoted)]) {
            for place in named(body, name) {
                into.times = into.times.saturating_add(read.times);
                into.unpartnered |= read.unpartnered || unpartnered(body, place);
            }
        }
    }
    found
}

/// Whether an outer JOIN of `body` may find no row of the relation named at `place`. Of one inside a
/// parenthesis it says so where `body` has an outer JOIN at all.
fn unpartnered(body: &str, place: usize) -> bool {
    let (mut depth, mut behind) = (0, String::new());
    for (at, byte, open) in plain(body) {
        if at < place {
            depth = open + i64::from(byte == b'(') - i64::from(byte == b')');
        } else if open == 0 {
            behind.push(char::from(byte));
        }
    }
    if depth > 0 {
        return body.contains("LEFT JOIN") || body.contains("RIGHT JOIN");
    }
    let operand = behind.split("UNION ").next().unwrap_or_default();
    body[..place].trim_end().ends_with("LEFT JOIN") || operand.contains("RIGHT JOIN")
}

/// The places behind a `FROM` or a `JOIN` of `body` where the name `quoted` stands.
fn named<'a>(body: &'a str, quoted: &'a str) -> impl Iterator<Item = usize> + 'a {
    let places = body.match_indices(quoted).map(|(at, _)| at);
    places.filter(move |at| {
        let word = body[..*at].trim_end().rsplit([' ', '\n', '(']).next();
        // `db`.`p0` ends with `p0` and is another name, as is `p0`.`c1`.
        matches!(word, Some("FROM" | "JOIN")) && !body[at + quoted.len()..].starts_with('.')
    })
}

/// The name and the body of each common table expression of `sql` in their order, and what follows them.
fn pieces(sql: &str) -> Vec<(&str, &str)> {
    let mut found = Vec::new();
    let mut rest = sql.trim_start();
    if let Some(ctes) = rest.strip_prefix("WITH ") {
        rest = ctes;
        while let Some((name, body)) = rest.split_once(" AS (") {
            let close = closing(body);
            let (Some(inside), Some(after)) = (body.get(..close), body.get(close + 1..)) else {
                break;
            };
            // `name` (`c0`, `c1`)
            let name = name.trim_start().split(" (").next().unwrap_or_default();
            found.push((name, inside));
            rest = after.trim_start();
            match rest.strip_prefix(',') {
                Some(next) => rest = next.trim_start(),
                None => break,
            }
        }
    }
    found.push(("", rest));
    found
}

/// The bytes of `sql` that stand outside its texts and names, with their places and how many
/// parentheses are open before each.
fn plain(sql: &str) -> impl Iterator<Item = (usize, u8, i64)> {
    let (mut quote, mut escaped, mut open) = (None, false, 0_i64);
    sql.bytes().enumerate().filter_map(move |(at, byte)| {
        if let Some(mark) = quote {
            if escaped {
                escaped = false;
            } else if byte == b'\\' && mark != b'`' {
                escaped = true;
            } else if byte == mark {
                quote = None;
            }
            return None;
        }
        if matches!(byte, b'\'' | b'"' | b'`') {
            quote = Some(byte);
            return None;
        }
        let before = open;
        open += i64::from(byte == b'(') - i64::from(byte == b')');
        Some((at, byte, before))
    })
}

fn closing(body: &str) -> usize {
    (plain(body).find(|&(_, byte, open)| byte == b')' && open == 0))
        .map_or(body.len(), |(at, ..)| at)
}

/// Whether MySQL stores the rows of the query `body` and merges it into no reader. An aggregate without
/// `GROUP BY` is not recognized, which only counts more reads than there are.
fn stores(body: &str) -> bool {
    let outside: String = (plain(body).filter(|&(.., open)| open == 0))
        .map(|(_, byte, _)| char::from(byte))
        .collect();
    outside.starts_with("SELECT DISTINCT")
        || [" LIMIT ", " GROUP BY ", " HAVING ", " OVER ", "UNION "]
            .iter()
            .any(|word| outside.contains(word))
}

/// The bytes of `sql` outside its texts and names.
fn outside(sql: &str) -> String {
    plain(sql).map(|(_, byte, _)| char::from(byte)).collect()
}

/// Whether the statement `sql` counts the values of an expression without the repeated ones.
#[must_use]
pub fn counts_distinct(sql: &str) -> bool {
    outside(sql).contains("COUNT(DISTINCT")
}

/// Whether the emitted SQL can look up a NULL, including in a membership test.
#[must_use]
pub fn null_lookup(sql: &str) -> bool {
    let sql = outside(sql);
    sql.contains(" IN (SELECT")
        || sql.contains(" IN (WITH")
        || (sql.contains(" OR ") || sql.contains(" AND ") && sql.contains("NOT "))
            && ["IS NULL", "IS NOT NULL", "<=>", "ISNULL("]
                .iter()
                .any(|word| sql.contains(word))
}

/// What the error says when MySQL may miss a NULL in the stored union.
#[must_use]
pub fn lookup_explanation((namespace, name): &(String, String)) -> String {
    format!(
        "view {namespace}.{name} uses UNION DISTINCT. MySQL may miss a NULL when a membership test \
         or an alternative in the statement or a view looks it up: store the rows of the union in a table first"
    )
}

/// The optimizer switches that the session of an attempt over `views` turns off. MySQL merges a view into
/// the statement, whose hint answers for the statement's own text alone.
#[must_use]
pub fn switches<'a>(views: impl Iterator<Item = &'a ViewTraits> + Clone) -> Vec<&'static str> {
    let any = |of: fn(&ViewTraits) -> bool| views.clone().any(of);
    let needs = [
        // server fault: test-moved-below-a-grouping
        (any(|v| v.groups), "derived_condition_pushdown=off"),
        // server fault: replanned-index-intersection
        (any(|v| v.conditions), "index_merge_intersection=off"),
        // server fault: semijoin-inside-an-outer-join
        (any(|v| v.tests), "materialization=off"),
        // server fault: duplicates-beside-an-antijoin
        // server fault: duplicates-in-a-repeated-subquery
        // server fault: rows-of-a-distinct-union-taken-for-one
        (
            any(|v| v.tests || v.joins || v.distinct_union),
            "duplicateweedout=off",
        ),
        // server fault: null-looked-up-in-batches
        (any(|v| v.joins), "batched_key_access=off"),
        // server fault: hash-join-run-again
        (any(|v| v.tests), "block_nested_loop=off"),
    ];
    (needs.iter().filter(|(need, _)| *need).map(|(_, off)| *off)).collect()
}

/// What the error says of a view that may choose its rows, by its `choice`, and is read again.
#[must_use]
pub fn again_explanation(
    (namespace, name): &(String, String),
    choice: &str,
    again: Again,
) -> String {
    let view = format!("{namespace}.{name}");
    let (reads, instead) = match again {
        Again::Statement(times) => (
            format!(
                "MySQL reads view {view} {} for this statement",
                if times == 2 {
                    "twice".to_owned()
                } else {
                    format!("{times} times")
                }
            ),
            format!(
                "read {view} once, in a query of its own with a limit or a distinct, whose rows MySQL \
                 stores, and read that query"
            ),
        ),
        Again::Check => (
            format!("verify=\"data\" reads view {view} before the statement does"),
            "store its rows in a table, and read that".to_owned(),
        ),
        Again::Pages => (
            format!("each page of a recoverable save reads view {view} again"),
            "store its rows in a table, and read that".to_owned(),
        ),
    };
    format!("{reads}, and its {choice} may choose other rows each time: {instead}")
}

/// What the error says of `column`, which the view computes and which the statement reads where an outer
/// JOIN may have no row; a recoverable save has such a JOIN in the SQL of each of its `pages`.
#[must_use]
pub fn computed_explanation(
    (namespace, name): &(String, String),
    column: &str,
    pages: bool,
) -> String {
    let view = format!("{namespace}.{name}");
    let (reader, instead) = if pages {
        (
            "a recoverable save",
            "store the rows of the view in a table",
        )
    } else {
        (
            "the statement",
            "JOIN a query that reads the view with a distinct or a limit, whose rows MySQL stores",
        )
    };
    format!(
        "view {view} computes {column}, {reader} reads it on the side of an outer JOIN, and MySQL may \
         compute it there for a row that is missing, where it is None: {instead}, or create the view \
         with ALGORITHM=TEMPTABLE"
    )
}

/// What the error says of a view that compares a text of a [`Spelling`] with one that is spelled otherwise,
/// and of one with a CAST to a text whose collation the catalog does not tell.
#[must_use]
pub fn spelling_explanation((namespace, name): &(String, String), collation: &str) -> String {
    if by_bytes(collation) {
        return format!(
            "view {namespace}.{name} was made under {collation} and holds a CAST AS CHAR, whose text has \
             utf8mb4_0900_ai_ci when the view is read, whatever the catalog says: create or replace the \
             view after SET NAMES utf8mb4"
        );
    }
    format!(
        "view {namespace}.{name} was made under {collation}. MySQL can compare, group or order text \
         from functions such as dayname(), date_format() or hex() differently in the reading session. \
         Give the function's text an explicit COLLATE in the view"
    )
}

/// What the error says of `column`, which the view computes in a subquery and of which the statement counts
/// the different values.
#[must_use]
pub fn counted_explanation((namespace, name): &(String, String), column: &str) -> String {
    format!(
        "view {namespace}.{name} computes {column} in a subquery, and MySQL may count its one value for \
         all rows wrongly in the count of the different values that the statement has: read the view in \
         a query of its own with a distinct or a limit, whose rows MySQL stores, or create the view with \
         ALGORITHM=TEMPTABLE"
    )
}

/// A negative and a positive test can meet inside the SQL or in a view. MySQL can print NOT IN
/// as IN ... IS FALSE. Count the tests inside a view conservatively.
#[must_use]
pub fn tests_both_ways(sql: &str, tests: bool) -> bool {
    let sql = outside(sql);
    let count = |word: &str| sql.matches(word).count();
    let all = count("EXISTS") + count("IN (SELECT");
    let negative = count("NOT EXISTS") + count("NOT IN (SELECT") + count("IS NOT TRUE");
    tests || (negative > 0 && all > 1)
}

/// What the error says of a view with a subquery in the condition of an outer JOIN, whose statement
/// [`tests_both_ways`].
#[must_use]
pub fn tests_explanation((namespace, name): &(String, String)) -> String {
    format!(
        "view {namespace}.{name} has a LEFT JOIN whose condition holds a subquery. \
         With subquery tests in the statement or its views, MySQL may return a row once for each \
         match of an `any` beside a `not any`: store the rows of the view in a table first"
    )
}

/// What the error says of a view whose own outer JOIN has a computed column behind it.
#[must_use]
pub fn astray_explanation((namespace, name): &(String, String)) -> String {
    format!(
        "view {namespace}.{name} reads a computed column behind an outer JOIN, and MySQL may compute it \
         for a row that has no partner: read the tables below the view, or give the relation with that \
         column a DISTINCT or a LIMIT, so that MySQL stores its rows first"
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_merged_expression_reads_its_view_once_for_each_reader() {
        let view = "`app`.`v`";
        let source = "WITH `p0` AS (SELECT `s0`.`id` AS `c0` FROM `app`.`v` AS `s0`)";
        for (sql, expected) in [
            ("SELECT 1".to_owned(), 0),
            (format!("{source} SELECT `t0`.`c0` FROM `p0` AS `t0`"), 1),
            // MySQL merges `p0`, so each of its readers reads the view.
            (
                format!("{source} SELECT 1 FROM `p0` AS `a` INNER JOIN `p0` AS `b` ON (1)"),
                2,
            ),
            (
                format!(
                    "{source}, `p1` AS (SELECT DISTINCT `c0` FROM `p0` AS `t0`), `p2` AS (SELECT * FROM (SELECT * FROM `p1` LIMIT 9) AS `s1`) SELECT 1 FROM `p2` AS `a` LEFT JOIN (SELECT * FROM `p1` LIMIT 9) AS `b` ON (1)"
                ),
                1,
            ),
            (
                format!(
                    "{source}, `p1` AS (SELECT `c0` FROM `p0` AS `t0` ORDER BY `c0` LIMIT 5) SELECT 1 FROM `p1` AS `a` JOIN `p1` AS `b`"
                ),
                1,
            ),
            // A LIMIT inside a subquery or a text stores nothing.
            (
                format!(
                    "{source}, `p1` AS (SELECT ' LIMIT )' FROM `p0` AS `t0` WHERE EXISTS (SELECT 1 FROM `t` LIMIT 1)) SELECT 1 FROM `p1` AS `a` JOIN `p1` AS `b`"
                ),
                2,
            ),
            // The common table expression that a copy replaces is read by nobody.
            (
                format!(
                    "{source} SELECT 1 FROM (SELECT `x`.`id` FROM `app`.`v` AS `x` LIMIT 9) AS `a`"
                ),
                1,
            ),
            (
                "SELECT `app`.`v`.`c` FROM `app`.`vv` JOIN `x`.`app`".to_owned(),
                0,
            ),
        ] {
            assert_eq!(reads(&sql, view).times, expected, "{sql}");
        }
    }

    #[test]
    fn a_read_is_unpartnered_on_the_side_that_an_outer_join_fills() {
        let source = "WITH `p0` AS (SELECT `s0`.`id` AS `c0` FROM `v` AS `s0`)";
        for (sql, expected) in [
            (
                "SELECT 1 FROM `v` AS `a` LEFT JOIN `t` AS `b` ON (1)",
                false,
            ),
            ("SELECT 1 FROM `t` AS `a` LEFT JOIN `v` AS `b` ON (1)", true),
            (
                "SELECT 1 FROM `v` AS `a` RIGHT JOIN `t` AS `b` ON (1)",
                true,
            ),
            (
                "SELECT 1 FROM `t` AS `a` RIGHT JOIN `v` AS `b` ON (1)",
                false,
            ),
            (
                "SELECT 1 FROM `t` AS `a` LEFT JOIN `u` AS `b` ON (1) INNER JOIN `v` AS `c` ON (1)",
                false,
            ),
            (
                "SELECT 1 FROM `v` AS `a` UNION ALL SELECT 1 FROM `t` AS `a` RIGHT JOIN `u` AS `b` ON (1)",
                false,
            ),
            (
                "SELECT 1 FROM `t` AS `a` LEFT JOIN (SELECT 1 FROM `v` AS `x`) AS `b` ON (1)",
                true,
            ),
            // MySQL merges `p0` and `p1` into the JOIN, and stores the rows of `p2`.
            (
                "{} , `p1` AS (SELECT `c0` FROM `p0` AS `t0`) SELECT 1 FROM `t` AS `a` LEFT JOIN `p1` AS `b` ON (1)",
                true,
            ),
            (
                "{} , `p2` AS (SELECT DISTINCT `c0` FROM `p0` AS `t0`) SELECT 1 FROM `t` AS `a` LEFT JOIN `p2` AS `b` ON (1)",
                false,
            ),
            (
                "{} SELECT 1 FROM `p0` AS `a` LEFT JOIN `t` AS `b` ON (`b`.`x` = ' RIGHT JOIN ')",
                false,
            ),
        ] {
            let sql = sql.replace("{} ", source).replace("{}", source);
            assert_eq!(reads(&sql, "`v`").unpartnered, expected, "{sql}");
        }
    }

    #[test]
    fn a_text_that_mysql_makes_has_a_spelling() {
        use Spelling::{Digits, Lower, Mixed, Title, Upper};
        let spelling = |name, args, format, english| {
            generated(name, args, format, english).map(|text| text.form)
        };
        for (name, format, expected) in [
            ("DAYNAME", None, Some(Title)),
            ("hex", None, Some(Upper)),
            ("md5", None, Some(Lower)),
            ("upper", None, None),
            ("date_format", Some("%Y-%m-%d %H:%i"), Some(Digits)),
            ("date_format", Some("%a, %M"), Some(Title)),
            ("date_format", Some("%Y-Q"), Some(Upper)),
            ("date_format", Some("%h:%i %p"), Some(Upper)),
            ("date_format", Some("%D"), Some(Lower)),
            ("date_format", Some("%M week"), Some(Mixed)),
            ("date_format", Some("%Yé"), Some(Mixed)),
            ("date_format", None, Some(Mixed)),
        ] {
            assert_eq!(
                spelling(name, 2, format, true),
                expected,
                "{name} {format:?}"
            );
        }
        for (name, format) in [
            ("monthname", None),
            ("DAYNAME", None),
            ("date_format", Some("%M")),
            ("date_format", Some("%b %a")),
            ("from_unixtime", Some("%W")),
        ] {
            assert_eq!(spelling(name, 2, format, false), Some(Mixed), "{name}");
        }
        for (of, fits, others) in [
            (
                Title,
                &["Monday", "Mon%", "", "Mon, Tue 5"][..],
                &["MONDAY", "monday", "Mönday"][..],
            ),
            (Upper, &["AB12", "%A"], &["ab", "Ab"]),
            (Lower, &["ab-12"], &["AB", "aB"]),
            (Mixed, &["12-"], &["a"]),
        ] {
            assert!(fits.iter().all(|text| of.fits(text)), "{of:?}");
            assert!(!others.iter().any(|text| of.fits(text)), "{of:?}");
        }
        assert!(COMPARES.iter().all(|name| refused(name).is_none()));
    }

    #[test]
    fn a_function_has_one_verdict() {
        for (names, why) in [
            (VOLATILE, Reason::Volatile),
            (SERVER, Reason::Server),
            (
                &["benchmark2", "gtid_subset", "match", "name_const"][..],
                Reason::Unknown,
            ),
        ] {
            for name in names {
                assert_eq!(refused(name), Some(why), "{name}");
            }
        }
        for (list, of) in [
            (BY_FIRST, LENIENT),
            (AGGREGATES, LENIENT),
            (CLOCK, LENIENT),
            (DOUBLES, &[STRICT, LENIENT].concat()[..]),
            (STEADY, AGGREGATES),
            (STEADY_OVER_ANY, STEADY),
        ] {
            assert!(list.iter().all(|name| has(of, name)));
        }
        for list in [STRICT, LENIENT] {
            assert!(list.is_sorted() && list.iter().all(|name| refused(name).is_none()));
        }
        assert!(STRICT.iter().all(|name| !has(LENIENT, name)));
    }
}
