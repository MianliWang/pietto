//! What a view, or the expression of a virtual generated column, may hold on PostgreSQL: calls that
//! the server's own functions answer from the rows alone. The catalog's row of each function
//! decides, so no list of names has to keep up with what people write; the lists here name the few
//! of the server's own that read the server, or that two reads of one view answer otherwise.
#![cfg_attr(
    not(test),
    deny(clippy::panic, clippy::unwrap_used, clippy::expect_used)
)]

use pietto_plan::_project::project_sql_emission_parameters::PyValue;

use crate::_project::project_execution_postgres::int;

/// The first OID that PostgreSQL gives none of the objects that its own catalog data name: a
/// smaller one is the server's own in each database and cannot be dropped (`FirstUnpinnedObjectId`).
const UNPINNED: i64 = 12_000;

/// Whether `oid` is that of an object which PostgreSQL's own catalog data name.
#[must_use]
pub fn is_own(oid: &PyValue) -> bool {
    whole(oid).is_some_and(|oid| (1..UNPINNED).contains(&oid))
}

/// `oid`, a type or the types of a function's arguments and result, that stand for the server and not
/// for a row: `oid`, `name`, the transactions, `refcursor`, `internal`, `xml` (its text follows
/// `xmloption`), `aclitem`, `oidvector` and the names of catalog objects (`regclass`, ...), each with
/// its array.
const SERVER_TYPES: &[i64] = &[
    19, 24, 26, 28, 29, 30, 142, 143, 1003, 1008, 1011, 1028, 1033, 1034, 1790, 2201, 2202, 2203,
    2204, 2205, 2206, 2207, 2208, 2209, 2210, 2211, 2281, 3734, 3735, 3769, 3770, 4089, 4090, 4096,
    4097, 4191, 4192, 5069,
];

/// The types whose text is read from the catalog: `aclitem` and the names of catalog objects.
const CATALOG_NAMES: &[i64] = &[
    24, 1008, 1033, 1034, 2202, 2203, 2204, 2205, 2206, 2207, 2208, 2209, 2210, 2211, 3734, 3735,
    3769, 3770, 4089, 4090, 4096, 4097, 4191, 4192,
];

/// `regconfig` and `regdictionary`, which a view names in `to_tsvector('english', body)`.
const SEARCH_NAMES: [i64; 2] = [3734, 3769];

/// Whether the constant of the type `oid` is a text search configuration or dictionary, and then
/// whether it is PostgreSQL's own: `initdb` makes these, below the OIDs of the user's objects
/// (`FirstNormalObjectId`). One of the user may call any parser or template. The bytes of the OID
/// are those of a little-endian server, as of each platform of the pinned image.
#[must_use]
pub fn search_name(oid: &PyValue, bytes: &[i128]) -> Option<bool> {
    whole(oid).filter(|oid| SEARCH_NAMES.contains(oid))?;
    let byte = |(place, byte): (usize, &i128)| byte.rem_euclid(256) << (8 * place);
    let named: i128 = bytes.iter().take(4).enumerate().map(byte).sum();
    Some((1..16_384).contains(&named))
}

/// Whether a value of the type `oid` has a text that names objects of the server.
#[must_use]
pub fn names_objects(oid: &PyValue) -> bool {
    whole(oid).is_some_and(|oid| CATALOG_NAMES.contains(&oid))
}

/// The stable functions whose answer follows `default_text_search_config`; their immutable twins
/// take the configuration as an argument.
const CONFIGURED: &[&str] = &[
    "get_current_ts_config",
    "json_to_tsvector",
    "jsonb_to_tsvector",
    "phraseto_tsquery",
    "plainto_tsquery",
    "to_tsquery",
    "to_tsvector",
    "ts_debug",
    "ts_headline",
    "ts_match_tq",
    "ts_match_tt",
    "websearch_to_tsquery",
];

/// The stable functions that read the server's state or its catalog, though no type says so.
const SERVER_READS: &[&str] = &[
    "current_schemas",
    "current_setting",
    "getdatabaseencoding",
    "row_security_active",
    "system_user",
    "ts_parse",
    "ts_token_type",
    "version",
    "xml_is_well_formed",
];
const SERVER_PREFIXES: &[&str] = &["pg_", "has_", "inet_", "txid_", "lo_", "to_reg"];

/// The functions of several rows that a view may call.
const SERIES: &[&str] = &["generate_series", "unnest"];

/// The aggregates that the order of their rows cannot change, and those of them that add numbers up,
/// whose last digits it changes over a Float.
const STEADY: &[&str] = &[
    "bit_and",
    "bit_or",
    "bit_xor",
    "bool_and",
    "bool_or",
    "count",
    "cume_dist",
    "dense_rank",
    "every",
    "max",
    "min",
    "mode",
    "percent_rank",
    "percentile_cont",
    "percentile_disc",
    "range_agg",
    "range_intersect_agg",
    "rank",
    "regr_count",
];
const STEADY_SUMS: &[&str] = &[
    "avg",
    "stddev",
    "stddev_pop",
    "stddev_samp",
    "sum",
    "var_pop",
    "var_samp",
    "variance",
];
const FLOATS: &[i64] = &[700, 701];

/// The types of a function's result that no failure with SQLSTATE 22003 or 22012 stands behind: of
/// Bool, Text, Date and the times, whose own errors have other states.
const UNCOUNTED: &[i64] = &[16, 19, 25, 1042, 1043, 1082, 1114, 1184, 2950];
/// The casts to a wider Int, which cannot fail.
const WIDENING: &[&str] = &["int28", "int48", "i2toi4"];

fn whole(value: &PyValue) -> Option<i64> {
    match value {
        PyValue::Int(value) => int(value),
        _ => None,
    }
}

fn text(value: &PyValue) -> &str {
    match value {
        PyValue::Str(value) => value.as_str().unwrap_or_default(),
        _ => "",
    }
}

/// Why a route reads no such view.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Reason {
    /// It is no object of PostgreSQL's own.
    Foreign,
    Volatile,
    /// It reads the server, or names its objects.
    Server,
    /// It follows `default_text_search_config`.
    Setting,
    /// It is no call but a form that no rule here reads.
    Form,
    /// Another transaction may answer it otherwise, and `recover()` reads in one.
    Later,
    /// A materialized view that was never filled.
    Empty,
    /// A table with row security, whose source names no role.
    Secured,
    /// Another role than the source names.
    Role,
    /// The policies of a table read the table again.
    Cycle,
    /// A relation of a schema that the premise does not name.
    Scope,
    /// A table with row security, none of whose permissive policies holds for the role that reads it.
    Shut,
}

/// A row of the catalog read `function`.
pub struct Function<'a>(pub &'a [PyValue]);

impl Function<'_> {
    fn cell(&self, at: usize) -> &PyValue {
        self.0.get(at).unwrap_or(&PyValue::None)
    }

    fn name(&self) -> &str {
        text(self.cell(2))
    }

    fn arguments(&self) -> impl Iterator<Item = i64> {
        (text(self.cell(6)).split_ascii_whitespace()).filter_map(|oid| oid.parse().ok())
    }

    /// The time at which the statement began, which no other statement of the transaction has.
    fn follows_statement(&self) -> bool {
        self.name() == "statement_timestamp"
    }

    /// Whether another transaction may answer the call otherwise.
    #[must_use]
    pub fn is_stable(&self) -> bool {
        text(self.cell(8)) != "i"
    }

    /// Why a view that calls it is refused, or `None`.
    #[must_use]
    pub fn refused(&self) -> Option<Reason> {
        let own = is_own(self.cell(0))
            && text(self.cell(1)) == "pg_catalog"
            && ["internal", "sql", "c"].contains(&text(self.cell(3)))
            && matches!(self.cell(9), PyValue::Bool(false))
            && matches!(self.cell(12), PyValue::None)
            && matches!(self.cell(14), PyValue::Bool(false));
        if !own {
            return Some(Reason::Foreign);
        }
        match text(self.cell(8)) {
            "i" => None,
            // The scan of `verify="data"` is another statement than the one that it stands for.
            "s" if self.follows_statement() => Some(Reason::Volatile),
            "s" => {
                let name = self.name();
                let configured = CONFIGURED.contains(&name);
                let state = SERVER_READS.contains(&name)
                    || SERVER_PREFIXES.iter().any(|p| name.starts_with(p));
                let server = (self.arguments().chain(whole(self.cell(7))))
                    .any(|oid| SERVER_TYPES.contains(&oid));
                if state || server {
                    Some(Reason::Server)
                } else {
                    configured.then_some(Reason::Setting)
                }
            }
            _ => Some(Reason::Volatile),
        }
    }

    /// Whether it gives several rows, by a function that no view may call.
    #[must_use]
    pub fn is_other_series(&self) -> bool {
        !matches!(self.cell(11), PyValue::Bool(false)) && !SERIES.contains(&self.name())
    }

    /// Whether the order of its rows may change what this aggregate gives.
    #[must_use]
    pub fn follows_order(&self) -> bool {
        let exact = !self.arguments().any(|oid| FLOATS.contains(&oid));
        !(STEADY.contains(&self.name()) || exact && STEADY_SUMS.contains(&self.name()))
    }

    /// Whether it gives its rows as an array.
    #[must_use]
    pub fn gathers(&self) -> bool {
        self.name() == "array_agg"
    }

    /// Whether a call may fail with SQLSTATE 22003 or 22012, which the statement's own operations
    /// have too.
    #[must_use]
    pub fn computes(&self) -> bool {
        let result = whole(self.cell(7));
        !(result.is_some_and(|oid| UNCOUNTED.contains(&oid)) || WIDENING.contains(&self.name()))
    }
}

/// The relation whose definition is read, and the column or the row security policy whose
/// expression it is.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Holder {
    pub relation: (String, String),
    pub column: Option<String>,
    pub policy: Option<String>,
}

impl std::fmt::Display for Holder {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let relation = written(&self.relation);
        match (&self.policy, &self.column) {
            (Some(policy), _) => write!(f, "policy {} of {relation}", word(policy)),
            (_, None) => write!(f, "view {relation}"),
            (_, Some(column)) => write!(f, "the generated column {} of {relation}", word(column)),
        }
    }
}

/// `text` with each control character as Rust escapes it.
fn shown(text: &str) -> String {
    let escaped = |c: char| match c {
        '"' | '\'' | '\\' => c.to_string(),
        _ => c.escape_debug().to_string(),
    };
    text.chars().map(escaped).collect()
}

/// `name` as a sentence writes it: in quotes where PostgreSQL would read it otherwise.
#[must_use]
pub fn word(name: &str) -> String {
    let plain = |c: char| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '_';
    if name.chars().all(plain) && !name.starts_with(|c: char| c.is_ascii_digit()) {
        return name.to_owned();
    }
    format!("\"{}\"", shown(&name.replace('"', "\"\"")))
}

/// The namespace and the name of a relation, or of another object, as [`word`] writes them.
#[must_use]
pub fn written((namespace, name): &(String, String)) -> String {
    format!("{}.{}", word(namespace), word(name))
}

/// What a refusal is about.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Named {
    /// An object of the catalog, whose name one more read tells.
    Function(i64),
    Operator(i64),
    Type(i64),
    Relation(i64),
    /// A form or a word of SQL.
    Word(String),
}

impl Named {
    /// The object with the OID `oid` of a tree or a catalog row, by `of`.
    #[must_use]
    pub fn object(of: fn(i64) -> Self, oid: &PyValue) -> Self {
        whole(oid).map_or_else(|| Self::Word("an object without a name".to_owned()), of)
    }

    /// The catalog read that names it, with its OID.
    #[must_use]
    pub fn read(&self) -> Option<(&'static str, i64)> {
        match self {
            Self::Function(oid) => Some(("function_name", *oid)),
            Self::Operator(oid) => Some(("operator_name", *oid)),
            Self::Type(oid) => Some(("type_name", *oid)),
            Self::Relation(oid) => Some(("relation_name", *oid)),
            Self::Word(_) => None,
        }
    }
}

/// What a definition holds that no route reads.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Refused {
    pub holder: Holder,
    pub of: Named,
    pub why: Reason,
}

impl Refused {
    /// The label of the refusal.
    #[must_use]
    pub fn label(&self) -> &'static str {
        match (self.why, &self.holder.policy) {
            (Reason::Empty, _) => "POSTGRES_SOURCE_VIEW_NOT_POPULATED",
            (Reason::Secured, _) => "POSTGRES_SOURCE_RLS_NOT_QUALIFIED",
            (Reason::Role, _) => "POSTGRES_SOURCE_RLS_ROLE",
            (Reason::Shut, _) => "POSTGRES_SOURCE_RLS_NO_POLICY",
            (Reason::Cycle, _) => "POSTGRES_SOURCE_CYCLE_OR_DEPTH",
            (Reason::Scope, _) => "POSTGRES_ADBC_DEPLOYMENT_PREMISE_SCOPE",
            (Reason::Form, None) => "POSTGRES_SOURCE_NODE_NOT_QUALIFIED",
            (Reason::Form, Some(_)) => "POSTGRES_SOURCE_POLICY_NODE_NOT_QUALIFIED",
            (_, None) => "POSTGRES_SOURCE_CALLABLE_NOT_QUALIFIED",
            (_, Some(_)) => "POSTGRES_SOURCE_POLICY_CALL_NOT_QUALIFIED",
        }
    }

    /// What the error says, where `name` is the name of what the refusal is about.
    #[must_use]
    pub fn explanation(&self, name: &str) -> String {
        let name = &shown(name);
        let holder = &self.holder;
        let relation = written(&holder.relation);
        let instead = match (&holder.policy, &holder.column) {
            (Some(_), _) => {
                "read the table as a role that the policy does not bind, or write the policy with \
                 current_user"
            }
            (_, None) => "read the tables below the view",
            (_, Some(_)) => "leave the column out of the query",
        };
        let holds = match self.of {
            Named::Type(_) => format!("{holder} computes with a value of the type {name}"),
            Named::Word(_) if self.why == Reason::Foreign => format!("{holder} uses {name}"),
            _ => format!("{holder} calls {name}"),
        };
        match self.why {
            Reason::Foreign if holder.policy.is_some() => format!(
                "{holds}, which is not PostgreSQL's own, so Pietto cannot tell which rows it hides: \
                 {instead}"
            ),
            Reason::Foreign => format!(
                "{holds}, which is not PostgreSQL's own, so Pietto cannot tell what it does: \
                 {instead}, or write the calculation in Pietto"
            ),
            Reason::Volatile if holder.policy.is_some() => {
                format!("{holds}, which may give another value at each call: {instead}")
            }
            Reason::Volatile => format!(
                "{holds}, which may give another value at each call: {instead}, or store its rows in \
                 a table or a materialized view"
            ),
            Reason::Server => {
                let of = match holder.policy {
                    None => "view",
                    Some(_) => "table",
                };
                format!("{holds}, which reads the server and not the rows of the {of}: {instead}")
            }
            Reason::Setting => format!(
                "{holds}, which follows the server's setting: name the configuration, as in \
                 to_tsvector('english', body)"
            ),
            Reason::Form if matches!(self.of, Named::Function(_)) => format!(
                "{holds}, which gives several rows, and of such functions this release reads only \
                 {}: {instead}",
                SERIES.join(" and ")
            ),
            Reason::Form => {
                format!("{holder} holds a form that this release does not read, {name}: {instead}")
            }
            Reason::Empty => format!(
                "materialized view {name} holds no rows yet: run REFRESH MATERIALIZED VIEW {name} \
                 first"
            ),
            Reason::Later => {
                let of = match holder.policy {
                    None => "view",
                    Some(_) => "table",
                };
                format!(
                    "{holds}, which may give another value when recover() reads the {of} again: \
                     {instead}, or store its rows in a table"
                )
            }
            Reason::Secured => format!(
                "{relation} has row security, so its rows depend on the role: add \
                 {{\"key\":\"row_security\",\"scope\":\"source\",\"value\":\"ROLE\"}} to the source's \
                 \"premises\", with the role that reads it for ROLE"
            ),
            Reason::Shut => format!(
                "{relation} has row security and no permissive policy for SELECT that holds for \
                 {name}, so the server shows this role no row at all: write a policy for {name}, or \
                 read the table as a role that has one"
            ),
            // The word is the sentence.
            Reason::Role | Reason::Cycle | Reason::Scope => name.clone(),
        }
    }
}

/// Whether the view with the `reloptions` text `options` reads its tables as the caller, or `None`
/// for an option that no rule here knows. PostgreSQL keeps a value as it was written, `on` too.
#[must_use]
pub fn reads_as_caller(options: &str) -> Option<bool> {
    let flag = |value: &str| match value.to_ascii_lowercase().as_str() {
        "true" | "tru" | "tr" | "t" | "yes" | "ye" | "y" | "on" | "1" => Some(true),
        "false" | "fals" | "fal" | "fa" | "f" | "no" | "n" | "off" | "of" | "0" => Some(false),
        _ => None,
    };
    let options = options.strip_prefix('{').unwrap_or(options);
    let options = options.strip_suffix('}').unwrap_or(options);
    let mut caller = false;
    for option in options.split(',').filter(|option| !option.is_empty()) {
        match option.split_once('=')? {
            ("security_invoker", value) => caller = flag(value)?,
            ("security_barrier", value) => drop(flag(value)?),
            ("check_option", "local" | "cascaded") => {}
            _ => return None,
        }
    }
    Some(caller)
}

/// The name of a node kind of a view's tree that no rule reads.
#[must_use]
pub fn form(tag: &str) -> String {
    let known = match tag {
        "CTECYCLECLAUSE" => "CYCLE",
        "CTESEARCHCLAUSE" => "SEARCH",
        "FIELDSELECT" => "a field of a row",
        "JSONCONSTRUCTOREXPR" | "JSONEXPR" | "JSONISPREDICATE" => {
            "an SQL/JSON form such as JSON_OBJECT"
        }
        "TABLEFUNC" => "XMLTABLE or JSON_TABLE",
        "XMLEXPR" => "an XML form such as XMLELEMENT",
        _ => return format!("the node {tag}"),
    };
    known.to_owned()
}

/// The array of a query's rows, in the order in which they come.
pub const ARRAY_QUERY: &str = "ARRAY(SELECT ...)";

/// What of a definition another read may answer otherwise: the holder and the word or the function.
pub type Unsteady = (Holder, Named);

/// What of a view, in the same snapshot, another scan of its tables may answer otherwise.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Choice {
    /// The OID of the relation whose definition holds it.
    pub relation: i64,
    pub unsteady: Unsteady,
    /// Whether it stands in a subquery of an output that PostgreSQL computes where the output is
    /// named: one read of the view then scans the tables once for each such place.
    pub copied: bool,
    /// Whether a definition below the source names such an output twice already.
    pub twice: bool,
    /// Whether it stands in an EXISTS of a condition or a policy, for which PostgreSQL has two plans:
    /// the partitions of one table take one each.
    pub split: bool,
    /// Whether each parallel worker may compute it for itself: in a subquery of an expression, or
    /// beside a JOIN.
    pub shared: bool,
}

/// What reads a view again.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Again<'a> {
    /// The statement, so many times in all.
    Statement(usize),
    /// A subquery of the statement, which PostgreSQL may copy or plan in two ways.
    Subquery,
    /// Each place that names an output of the source, or the two plans of an EXISTS in it.
    Output,
    /// The statement, through this other source too.
    Through(&'a (String, String)),
    /// Each page of a recoverable save.
    Pages,
    /// The scan of `verify="data"`, before the statement.
    Check,
}

/// What the error says of a source `relation` that is read `again` and of which `unsteady`, with the
/// name `name`, may give other rows each time.
#[must_use]
pub fn read_twice(
    relation: &(String, String),
    again: Again<'_>,
    (holder, of): &Unsteady,
    name: &str,
) -> String {
    let name = shown(name);
    let own = holder.relation == *relation && holder.policy.is_none();
    let source = written(relation);
    // Where another definition holds it, the source is a view over a view or a table with a policy.
    let view = if own {
        format!("view {source}")
    } else {
        source.clone()
    };
    let what = if own {
        format!("its {name}")
    } else {
        format!("the {name} of {holder}")
    };
    let other = match of {
        Named::Word(word) if word != ARRAY_QUERY => "choose other rows",
        _ => "give other values",
    };
    let policy =
        "write the policy without it, or let the policy read a table that stores the choice";
    let store = match holder.policy {
        Some(_) => policy,
        None => "store its rows in a table or a materialized view, and read that",
    };
    let (reads, instead) = match again {
        Again::Pages => (
            format!("each page of a recoverable save reads {view} again"),
            match holder.policy {
                Some(_) => policy.to_owned(),
                None => "store its rows in a table, and read that".to_owned(),
            },
        ),
        Again::Check => (
            format!("verify=\"data\" reads {view} before the statement does"),
            store.to_owned(),
        ),
        Again::Subquery => (
            format!(
                "the statement reads {view} in a subquery (`any`, `in`, `exists`, `scalar` or a rule \
                 `references`), which PostgreSQL may run more than once"
            ),
            format!("join it, or {store}"),
        ),
        Again::Output => (
            format!(
                "PostgreSQL may run a subquery of {view} more than once, for each place that names its \
                 value or by two plans"
            ),
            store.to_owned(),
        ),
        Again::Through(first) => {
            let held = written(&holder.relation);
            let through = |source: &(String, String)| match *source == holder.relation {
                true => "itself".to_owned(),
                false => format!("through {}", written(source)),
            };
            let read = format!("reads {held} {} and {}", through(first), through(relation));
            let instead = match holder.policy {
                Some(_) => policy.to_owned(),
                None => format!(
                    "store the rows of {held} in a table or a materialized view, and read that"
                ),
            };
            (format!("the statement {read}"), instead)
        }
        Again::Statement(times) => {
            let times = match times {
                2 => "twice".to_owned(),
                times => format!("{times} times"),
            };
            (
                format!("the statement reads {view} {times}"),
                format!("read {source} once, in a query of its own, and read that query"),
            )
        }
    };
    format!("{reads}, and {what} may {other} each time: {instead}")
}
