//! Mirror of `pietto.execution._sqlite` (`src/pietto/execution/_sqlite.py`, 883 lines; Pietto 191f0eed).
#![allow(
    clippy::too_many_arguments,
    clippy::type_complexity,
    clippy::new_without_default
)] // Python signatures kept (RS-6)
#![allow(
    clippy::should_implement_trait,
    clippy::wrong_self_convention,
    clippy::upper_case_acronyms,
    clippy::enum_variant_names
)] // Python names kept (RS-6)

use std::collections::{BTreeSet, HashSet};
use std::sync::Arc;

use arrow_array::RecordBatch;
use arrow_schema::SchemaRef;

use crate::execution::_duckdb::counts_hold;
use crate::execution::_errors::{
    Failure, RESULT_ERROR, Raised, failure, project, request_failure, sqlite_explanation,
};
use crate::execution::_handle::{Asked, Facts, once, rule_failure};
use crate::execution::_query::Template;
use crate::py::Value;
use pietto_emit::_project::project_catalog_storage::{
    Affinity, ColumnType, affinity, keeps_decimal, storages, view_column,
};
use pietto_emit::_project::project_duckdb_emission::{CountBounds, TemplateFacts};
use pietto_emit::_project::project_premises::sqlite_relied_keys;
use pietto_emit::_project::project_sqlite_contract::FAMILY;
use pietto_emit::_project::project_sqlite_contract::SQLiteSource;
use pietto_emit::_project::project_sqlite_decimals as decimals;
use pietto_emit::_project::project_sqlite_emission::EPOCH;
use pietto_emit::_project::project_sqlite_emission::{
    SQLiteArtifact, counts, declared_units, verify_artifact,
};
use pietto_emit::py::EmissionOutcomeOrDuckDBEmissionOrSQLiteEmission as Outcome;
use pietto_exec::_project::project_check_execution::{CheckRun, CheckedRule, sample};
use pietto_exec::_project::project_duckdb_result::{
    self as duckdb_result, DuckDBBatch, DuckDBBatches, Table,
};
use pietto_exec::_project::project_execution::{
    ExecutionError, ExecutionFailure, ExecutionFailureBase, ExecutionOutcome, pinned,
};
use pietto_exec::_project::project_premise_verification::{
    FailedPremise, PremiseSubject, RefusedView,
};
use pietto_exec::_project::project_sqlite_result as sqlite_result;
use pietto_plan::_project::project_sql_emission_parameters::parameter_valid;
use pietto_plan::_project::project_sql_plan::Raised as PlanRaised;
use pietto_plan::_project::project_sql_plan_reads::read_values;
use pietto_project_base::_project::project_compiled_schema::Value as CompiledValue;
use pietto_project_core::_project::module_catalog::occ_def_name;
use pietto_project_core::ports::PyValue;
use pietto_semantic::semantic::decimal_types::DecimalType;
use pietto_semantic::semantic::model::EffectiveNullability;
use pietto_sql::sql::sqlite_calendar::{FIRST_TIME, LAST_TIME};
use pyvalue::PyStr;
use pyvalue::json::{Key, Value as Json};

/// Test seam (feature `forge-hooks`, L5 rulings 2026-12-07): the value a test installed under
/// Python's name (`monkeypatch.setattr(route, NAME, value)`), else `value`.
#[cfg_attr(not(feature = "forge-hooks"), allow(unused_variables))]
pub(crate) fn patched<T: 'static>(name: &str, value: T) -> T {
    #[cfg(feature = "forge-hooks")]
    if let Some(replacement) = pietto_emit::_project::forge_hooks::hook::<fn() -> T>(name) {
        return replacement();
    }
    value
}

/// py: `execution/_sqlite.py:46`
pub const MAX_FILE_BYTES: i64 = 128 * 1024 * 1024;

/// py: `execution/_sqlite.py:47`
pub const MAX_SOURCE_ROWS: i64 = 1048576;

/// py: `execution/_sqlite.py:49`
pub const PROGRESS_STEPS: i64 = 10000;

/// The same while the rows of a view are read, whose steps the file's author wrote: a call of a
/// function is one of them, and can take many milliseconds.
const VIEW_PROGRESS_STEPS: i64 = 100;

/// What the values that the program of one view holds at once can take: SQLite bounds the length of
/// one value and not their number, so each may have an equal part of this.
const VIEW_VALUES_BYTES: i64 = 512 * 1024 * 1024;

/// The steps of a program, as EXPLAIN names them, each of which makes or copies one value or row.
const VALUE_STEPS: [&str; 12] = [
    "AggFinal",
    "AggInverse",
    "AggStep",
    "AggValue",
    "Column",
    "Concat",
    "Copy",
    "Function",
    "MakeRecord",
    "PureFunc",
    "RowData",
    "SorterData",
];

/// py: `execution/_sqlite.py:51`
pub const FETCH_ROWS: i64 = 4096;

/// py: `execution/_sqlite.py:61`: the functions the compiled statement and the value check call;
/// a window function arrives under its lower-case name too.
pub static CALLS: std::sync::LazyLock<std::collections::BTreeSet<String>> =
    std::sync::LazyLock::new(|| {
        use pietto_emit::_project::project_sqlite_sql::{
            FLOAT_FAILURE, FUNCTIONS, SCALARS, WINDOWS,
        };
        use pietto_sql::sql::sqlite_calendar::CALENDAR_FUNCTIONS;
        FUNCTIONS
            .iter()
            .chain(WINDOWS)
            .chain(SCALARS)
            .map(|(_, name)| name)
            .chain(CALENDAR_FUNCTIONS)
            .map(|name| name.to_lowercase())
            .chain(["typeof", "abs", "round", FLOAT_FAILURE].map(str::to_owned))
            .collect()
    });

/// The function that the fixed statement of a `domain` rule calls beside [`CALLS`].
const CHECK_CALL: &str = "char";

/// The date and time functions, each of which takes `now`, or an argument left out, as the time of
/// the call. `PRAGMA function_list` calls them deterministic.
const DATES: [&str; 7] = [
    "date",
    "datetime",
    "julianday",
    "strftime",
    "time",
    "timediff",
    "unixepoch",
];

/// The flag of `PRAGMA function_list` for a function whose value follows from its arguments.
const DETERMINISTIC: i64 = 0x800;

/// Why the route does not read a view: what the error text says.
const VIEW_FOREIGN: &str = "the view, or a view below it, calls a function that is not SQLite's \
    own, or that SQLite lets no view call, so Pietto cannot tell what it does: read the tables \
    below the view, or write the calculation in Pietto";
const VIEW_OWN_VALUE: &str = "the view, or a view below it, calls a function whose value does not \
    follow from the rows, as that of random() does not: read the tables below the view, or store \
    its rows in a table";
const VIEW_CLOCK: &str = "the view, or a view below it, calls a date function without a time, \
    with 'now', 'subsec' or 'subsecond' as the time, or with 'localtime' or 'utc', so its value \
    follows the computer's clock or time zone. Compare with a parameter in Pietto, or store the \
    rows of the view in a table";
const VIEW_TABLE: &str = "the view, or a view below it, reads a table function or one of SQLite's \
    own tables: read the tables below the view";
const VIEW_BROKEN: &str = "SQLite cannot compile the view, or a view below it. Check its tables, \
    columns and functions. A table function that only the sqlite3 shell adds, such as \
    generate_series, is unavailable on sqlite_file";
const VIEW_BYTES: &str = "the rows of the statement's views, and of the views below them that several \
    of them read, take more than 128 MiB, the most that sqlite_file keeps: read the tables below \
    the view, or a view with fewer columns or rows";
const VIEW_FAILED: &str = "a calculation in the view, or in a view below it, failed while its rows \
    were read: read it in the sqlite3 shell, which says why, and correct the data or the view";

/// The tokens of a view's text: the first character of a quoted one, `a` of a name, a keyword or a
/// number, else the character itself; and the text of the first two kinds in lower case.
fn tokens(sql: &str) -> Vec<(char, String)> {
    let name = |c: char| c.is_ascii_alphanumeric() || matches!(c, '_' | '$') || !c.is_ascii();
    let mut tokens = vec![];
    let mut rest = sql;
    while let Some(first) = rest.chars().next() {
        let after = &rest[first.len_utf8()..];
        let past = |from: usize, end: &str| {
            let after = &rest[from..];
            after.find(end).map_or("", |at| &after[at + end.len()..])
        };
        if rest.starts_with("--") {
            rest = past(2, "\n");
        } else if rest.starts_with("/*") {
            rest = past(2, "*/");
        } else if let '\'' | '"' | '`' | '[' = first {
            let close = if first == '[' { "]" } else { &rest[..1] };
            rest = past(1, close);
            let inner = &after[..(after.len() - rest.len()).saturating_sub(1)];
            tokens.push((first, inner.to_ascii_lowercase()));
        } else if first == '\u{feff}' {
            // SQLite treats a byte order mark at the start of a token as a space.
            rest = after;
        } else if name(first) {
            let end = rest.find(|c| !name(c)).unwrap_or(rest.len());
            tokens.push(('a', rest[..end].to_ascii_lowercase()));
            rest = &rest[end..];
        } else {
            if !first.is_whitespace() {
                tokens.push((first, String::new()));
            }
            rest = after;
        }
    }
    tokens
}

/// The date function that reads the clock or the computer's time zone. SQLite also takes
/// double quotes for a text where no column has that name. A time the view computes or the
/// file holds is not seen here.
fn reads_clock<'a>(tokens: &'a [(char, String)], date: &'a str) -> Option<&'a str> {
    let last_time = |function: &str| match function {
        "strftime" | "timediff" => 2,
        _ => 1,
    };
    // The function, if any, and the current argument at each open parenthesis.
    let mut open: Vec<(&str, usize)> = vec![];
    for (at, (first, text)) in tokens.iter().enumerate() {
        match (first, text.as_str()) {
            ('(', _) => {
                let function = at.checked_sub(1).map_or("", |i| &tokens[i].1);
                let empty = tokens.get(at + 1).is_some_and(|token| token.0 == ')');
                open.push((function, usize::from(!empty)));
            }
            (')', _) => {
                if let Some((function, arguments)) = open.pop()
                    && DATES.contains(&function)
                    && arguments < last_time(function)
                {
                    return Some(function);
                }
            }
            (',', _) => {
                if let Some((_, arguments)) = open.last_mut() {
                    *arguments += 1;
                }
            }
            ('\'' | '"', "now" | "localtime" | "utc" | "subsec" | "subsecond") => {
                let call = open.iter().rev().find(|(name, _)| DATES.contains(name));
                // As a format or a modifier it does not supply the time.
                if matches!(text.as_str(), "subsec" | "subsecond")
                    && let Some(&(name, arg)) = call
                    && (arg > last_time(name) || (name == "strftime" && arg == 1))
                {
                    continue;
                }
                // A literal can reach a date function through a WITH or another view.
                return Some(call.map_or(date, |(name, _)| *name));
            }
            _ => {}
        }
    }
    None
}

/// Whether a WITH in this text has a part of the name `name`, in lower case.
fn names_part(tokens: &[(char, String)], name: &str) -> bool {
    let word = |at: usize, words: &[&str]| {
        (tokens.get(at)).is_some_and(|(kind, text)| *kind == 'a' && words.contains(&&**text))
    };
    let is = |at: usize, kind: char| tokens.get(at).is_some_and(|token| token.0 == kind);
    (1..tokens.len()).any(|at| {
        (tokens[at].1 == name)
            && (is(at - 1, ',') || word(at - 1, &["with", "recursive"]))
            && (is(at + 1, '(')
                || word(at + 1, &["as"])
                    && (is(at + 2, '(') || word(at + 2, &["not", "materialized"])))
    })
}

/// Whether SQLite may give two readers of a view of this text other rows, by the columns that each
/// names: not where one SELECT takes each row of its tables that passes its tests. An aggregate, which
/// this does not see, may too.
fn may_choose(tokens: &[(char, String)]) -> bool {
    let words = || tokens.iter().filter(|token| token.0 == 'a');
    words().filter(|token| token.1 == "select").count() > 1
        || words().any(|(_, word)| {
            let word = word.as_str();
            matches!(
                word,
                "distinct" | "except" | "group" | "intersect" | "limit" | "union"
            )
        })
}

/// py: `execution/_sqlite.py:70`
pub const PRAGMAS: &[(&str, bool)] = &[
    ("function_list", false),
    ("schema_version", false),
    ("encoding", false),
    ("table_list", true),
    ("index_list", true),
    ("table_xinfo", true),
    ("integrity_check", true),
];

/// py: `execution/_sqlite.py:78`: the logical type of each storage kind.
pub static _TAGS: std::sync::LazyLock<std::collections::BTreeMap<&'static str, &'static str>> =
    std::sync::LazyLock::new(|| {
        pietto_emit::_project::project_sqlite_emission::STORAGES
            .iter()
            .map(|(tag, kind)| (*kind, *tag))
            .chain((decimals::STORAGES.iter()).map(|(kind, _)| (*kind, "Decimal")))
            // The time in UTC, as text or as a number.
            .chain([("sqlite_instant_text_us", "Timestamp"), (EPOCH, "Int")])
            .collect()
    });

/// py: `execution/_sqlite.py:82`: the live query of a VERIFIED SQLite document and the installed
/// code identity it was compiled with; the `sqlite_file` route executes it.
#[derive(Debug)]
pub struct SQLiteTemplate {
    pub emission: Arc<SQLiteArtifact>,
    /// `supported_compatibility()` of the composition root (crate-dag 4.2, context value).
    pub compatibility: Vec<CompiledValue>,
}
pyvalue::identity_eq!(SQLiteTemplate);
impl SQLiteTemplate {
    /// py: line 89
    pub fn __repr__(&self) -> String {
        "SQLiteTemplate(emission=...)".to_owned()
    }
    /// py: line 92: module, kind, name, family, release, literal policy, slot tags and header
    /// parameters, as `query_facts` gives them on the other targets.
    pub fn facts(&self) -> Result<TemplateFacts, PlanRaised> {
        let ast = &*self.emission.arena;
        let checked = &self.emission.checked;
        let owner = &checked.selected_owner;
        let module = (checked.completed.semantic_result.modules)
            .get(owner.module_position as usize)
            .ok_or_else(|| PlanRaised::new("IndexError", "tuple index out of range"))?;
        let plan = self.emission.plan().ok_or_else(|| {
            PlanRaised::new(
                "AttributeError",
                "'ProjectSQLPlanUnavailable' object has no attribute 'parameters'",
            )
        })?;
        Ok((
            module.path.clone(),
            owner.identity.declaration_kind.value().to_owned(),
            occ_def_name(ast, &owner.definition)
                .unwrap_or_default()
                .to_owned(),
            FAMILY.to_owned(),
            self.emission.contract.release.clone(),
            "preserve".to_owned(),
            Vec::new(),
            (plan.parameters.iter())
                .map(|p| {
                    (
                        ast.get(p.declaration).name.clone(),
                        p.tag.clone(),
                        p.value_type.nullability == EffectiveNullability::Nullable,
                    )
                })
                .collect(),
        ))
    }
}

/// py: `execution/_sqlite.py:116`: the live template of a VERIFIED outcome whose artifact
/// verifies afresh; None for any other status (the command's failure document).
///
/// # Errors
/// `ValueError("BINDING_ARTIFACT")`.
pub fn prepare_sqlite_live_template(
    outcome: &Outcome,
    supported: &[CompiledValue],
) -> Result<Option<Arc<SQLiteTemplate>>, PlanRaised> {
    let (status, artifact) = match outcome {
        Outcome::EmissionOutcome(o) => (&o.status, o.artifact.is_some()),
        Outcome::DuckDBEmission(o, _) => (&o.status, o.artifact.is_some()),
        Outcome::Warehouse(_) => return Ok(None),
        Outcome::SQLiteEmission(o) => (&o.status, o.artifact.is_some()),
    };
    if status != "VERIFIED" || !artifact {
        return Ok(None);
    }
    match outcome {
        Outcome::SQLiteEmission(o) => match &o.artifact {
            Some(artifact) if verify_artifact(artifact) => Ok(Some(Arc::new(SQLiteTemplate {
                emission: artifact.clone(),
                compatibility: supported.to_vec(),
            }))),
            _ => Err(PlanRaised::value_error("BINDING_ARTIFACT")),
        },
        _ => Err(PlanRaised::value_error("BINDING_ARTIFACT")),
    }
}

/// py: `execution/_sqlite.py:129`
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct SQLiteSourceField {
    pub column: String,
    pub tag: String,
    pub nullable: bool,
    /// The least and the greatest `Int`, or units of a `Decimal`.
    pub bounds: Option<(i64, i64)>,
    pub max_characters: Option<i64>,
    /// How the file keeps a `Decimal`, and its decimal places.
    pub decimal: Option<(decimals::Storage, u32)>,
}

/// py: `execution/_sqlite.py:142`
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct SQLiteSourceTable {
    pub name: String,
    /// The fields that the statement reads (`read_values`) and those of `keys`, in shape order.
    pub fields: Vec<std::sync::Arc<crate::execution::_sqlite::SQLiteSourceField>>,
    /// The keys on which the statement relies, each as positions in `fields`.
    pub keys: Vec<Vec<usize>>,
}

/// py: `execution/_sqlite.py:153`
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct SQLiteExecutionFacts {
    pub sources: Vec<std::sync::Arc<crate::execution::_sqlite::SQLiteSourceTable>>,
    pub sql: String,
    pub result: Vec<(String, String, bool)>,
    pub uses: Vec<i64>,
    pub parameters: Vec<(String, String, bool)>,
    /// Each parameter that is a window count, a frame offset or a LIMIT, with the least value
    /// that its place admits: SQLite reads a negative LIMIT as none.
    pub counts: Vec<CountBounds>,
    /// Whether it can return more rows than its sources hold: it joins them, or adds the rows of
    /// several SELECTs.
    pub joined: bool,
    /// How many relations the statement's `WITH` holds.
    pub relations: usize,
    /// The local CTE of a verified recursive compound, never a source or view.
    pub recursive_relation: Option<&'static str>,
}

fn get<'v>(value: &'v Json, key: &str) -> Result<&'v Json, PlanRaised> {
    match value {
        Json::Object(items) => items.iter().find_map(|(k, v)| match k {
            Key::Str(text) if text.as_str() == Some(key) => Some(v),
            _ => None,
        }),
        _ => None,
    }
    .ok_or_else(|| PlanRaised::new("KeyError", &format!("'{key}'")))
}

fn text(value: &Json) -> Result<String, PlanRaised> {
    match value {
        Json::Str(text) => Ok(text.as_str().unwrap_or_default().to_owned()),
        _ => Err(PlanRaised::value_error("BINDING_ARTIFACT")),
    }
}

/// `int(value)` of an `int` (or a decimal `str`) that fits.
fn int(value: &Json) -> Result<i64, PlanRaised> {
    let digits = match value {
        Json::Int(n) => n.decimal_unlimited(),
        Json::Str(text) => text.as_str().unwrap_or_default().trim().to_owned(),
        Json::Bool(b) => i64::from(*b).to_string(),
        _ => return Err(PlanRaised::new("TypeError", "int() argument")),
    };
    digits
        .parse()
        .map_err(|_| PlanRaised::value_error("invalid literal for int()"))
}

fn boolean(value: &Json) -> Result<bool, PlanRaised> {
    match value {
        Json::Bool(b) => Ok(*b),
        _ => Err(PlanRaised::value_error("BINDING_ARTIFACT")),
    }
}

/// py: `execution/_sqlite.py:169`: `keys` as positions of the source's declared fields, and `reads`
/// for each of these whether the statement reads it.
///
/// # Errors
/// `KeyError` for a representation without the read key.
pub fn _source_table(
    entry: &SQLiteSource,
    reads: &[bool],
    keys: &[Vec<usize>],
) -> Result<Arc<SQLiteSourceTable>, PlanRaised> {
    let mut declared = entry.fields.clone();
    declared.sort_by_key(|f| f.ordinal);
    let mut fields = Vec::new();
    let mut places = std::collections::HashMap::new();
    for (position, field) in declared.iter().enumerate() {
        let read = *(reads.get(position))
            .ok_or_else(|| PlanRaised::new("IndexError", "list index out of range"))?;
        if !read && !keys.iter().any(|key| key.contains(&position)) {
            continue;
        }
        places.insert(position, fields.len());
        let representation = &field.representation;
        let kind = text(get(get(representation, "storage")?, "kind")?)?;
        let tag = *_TAGS
            .get(kind.as_str())
            .ok_or_else(|| PlanRaised::new("KeyError", &format!("'{kind}'")))?;
        let domain = get(representation, "domain")?;
        let decimal = decimals::Storage::of(&kind)
            .map(|storage| {
                let scale = u32::try_from(int(get(domain, "scale")?)?);
                let scale = scale.map_err(|_| PlanRaised::value_error("BINDING_ARTIFACT"))?;
                Ok::<_, PlanRaised>((storage, scale))
            })
            .transpose()?;
        fields.push(Arc::new(SQLiteSourceField {
            column: field.column.clone(),
            tag: tag.to_owned(),
            nullable: boolean(get(representation, "nullable")?)?,
            bounds: match decimal {
                Some((_, scale)) => {
                    let (precision, scale) = (int(get(domain, "precision")?)?, scale.into());
                    let units = declared_units(domain, DecimalType { precision, scale })
                        .and_then(|(low, high)| Some((low.try_into().ok()?, high.try_into().ok()?)))
                        .ok_or_else(|| PlanRaised::value_error("BINDING_ARTIFACT"))?;
                    Some(units)
                }
                None if kind == EPOCH => Some((FIRST_TIME, LAST_TIME)),
                None if tag == "Int" => {
                    Some((int(get(domain, "min")?)?, int(get(domain, "max")?)?))
                }
                None => None,
            },
            decimal,
            max_characters: if tag == "Text" {
                Some(int(get(domain, "max_characters")?)?)
            } else {
                None
            },
        }));
    }
    let keys = (keys.iter())
        .map(|key| {
            (key.iter())
                .map(|position| places.get(position).copied())
                .collect::<Option<Vec<_>>>()
        })
        .collect::<Option<Vec<_>>>()
        .ok_or_else(|| PlanRaised::new("IndexError", "list index out of range"))?;
    Ok(Arc::new(SQLiteSourceTable {
        name: entry.name.clone(),
        fields,
        keys,
    }))
}

/// py: `execution/_sqlite.py:202`: the facts of a live template whose artifact verifies afresh;
/// any other value is BINDING_ARTIFACT.
///
/// # Errors
/// `ValueError("BINDING_ARTIFACT")`, or what reading the verified artifact raises.
#[deny(clippy::panic, clippy::unwrap_used, clippy::expect_used)]
pub fn execution_facts(template: &Template) -> Result<Arc<SQLiteExecutionFacts>, PlanRaised> {
    let binding = || PlanRaised::value_error("BINDING_ARTIFACT");
    let Template::SQLite(template) = template else {
        return Err(binding());
    };
    if !verify_artifact(&template.emission) {
        return Err(binding());
    }
    let artifact = &template.emission;
    let document = pyvalue::json_read::loads_bytes(&artifact.document, &mut Default::default())?;
    let plan = artifact.plan().ok_or_else(binding)?;
    let tables = artifact.ast.tables();
    let statement = read_values(plan);
    let relied = sqlite_relied_keys(artifact)?;
    let mut sources = Vec::new();
    for (source, keys) in plan.sources.iter().zip(&relied) {
        let owner = source.source.owner();
        let entries: Vec<_> = (artifact.contract.sources.iter())
            .filter(|s| Arc::ptr_eq(&s.owner, &owner))
            .collect();
        let [entry] = entries[..] else {
            return Err(PlanRaised::value_error(if entries.is_empty() {
                "not enough values to unpack (expected 1, got 0)"
            } else {
                "too many values to unpack (expected 1)"
            }));
        };
        // A source that only a value which nothing reads names is not in the SQL.
        let Some(index) = tables.iter().position(|name| *name == entry.name) else {
            continue;
        };
        let reads: Vec<bool> = (plan.source_ports.iter())
            .filter(|port| Arc::ptr_eq(&port.owner, &source.r#ref))
            .map(|port| statement.contains(&port.r#ref))
            .collect();
        sources.push((index, _source_table(entry, &reads, keys)?));
    }
    sources.sort_by_key(|(index, _)| *index);
    let mut servers: Vec<(i64, i64)> = Vec::new();
    let uses = match get(&document, "parameter_uses")? {
        Json::Array(items) => items,
        _ => return Err(binding()),
    };
    for parameter_use in uses {
        let parameter = int(get(get(parameter_use, "owner")?, "parameter")?)?;
        let server = int(get(parameter_use, "server_index")?)?;
        match servers.iter().find(|(k, _)| *k == server) {
            Some((_, first)) if *first != parameter => return Err(binding()),
            Some(_) => {}
            None => servers.push((server, parameter)),
        }
    }
    servers.sort_unstable();
    if !(servers.iter().enumerate()).all(|(k, (server, _))| *server == k as i64 + 1) {
        return Err(binding());
    }
    let columns = match get(&document, "columns")? {
        Json::Array(items) => items,
        _ => return Err(binding()),
    };
    let result = (columns.iter())
        .map(|c| {
            let representation = get(c, "representation")?;
            let mut storage = text(get(get(representation, "storage")?, "kind")?)?;
            if storage == decimals::RESULT {
                let domain = get(representation, "domain")?;
                let digits = |key| int(get(domain, key)?);
                storage = format!("{storage}({}, {})", digits("precision")?, digits("scale")?);
            } else if text(get(get(representation, "domain")?, "kind")?)? == "duration" {
                storage = sqlite_result::DURATION.to_owned();
            }
            Ok((
                text(get(c, "label")?)?,
                storage,
                boolean(get(c, "nullable")?)?,
            ))
        })
        .collect::<Result<Vec<_>, PlanRaised>>()?;
    Ok(Arc::new(SQLiteExecutionFacts {
        sources: sources.into_iter().map(|(_, table)| table).collect(),
        sql: String::from_utf8(artifact.sql.clone())
            .map_err(|_| PlanRaised::new("UnicodeDecodeError", "'utf-8' codec can't decode"))?,
        result,
        uses: servers
            .into_iter()
            .map(|(_, parameter)| parameter)
            .collect(),
        parameters: template.facts()?.7,
        counts: (counts(&artifact.ast).into_iter())
            .map(|(node, least)| (node.parameter, (least, i64::MAX)))
            .collect(),
        joined: !plan.joins.is_empty()
            || (artifact.ast.selects())
                .any(|select| select.set.is_some() || !select.grouping_sets.is_empty()),
        relations: artifact.ast.relations.len(),
        recursive_relation: artifact.ast.recursive_relation(),
    }))
}

/// py: `execution/_sqlite.py:241`: the values of `?1`, `?2`, ...; no value slots and exactly
/// the declared header parameters, each of its exact type and without NUL in a `Text`
/// (`BindingError` words, PIE-R1006). `parameters` is execute()'s checked copy.
pub fn _bound(
    facts: &SQLiteExecutionFacts,
    values: &Value,
    parameters: Option<&[(Value, Value)]>,
) -> Result<Vec<PyValue>, Box<Raised>> {
    let arguments = crate::execution::_duckdb::_supplied(
        values,
        parameters,
        facts
            .parameters
            .iter()
            .map(|(name, tag, nullable)| (name.as_str(), tag.as_str(), *nullable)),
        |ordinal, tag, value| {
            parameter_valid(tag, value, FAMILY, None)
                && counts_hold(&facts.counts, ordinal, value)
                && !(tag == "Text"
                    && matches!(value, PyValue::Str(text) if text.code_points().any(|c| c == 0)))
        },
    )?
    .into_iter()
    .zip(&facts.parameters)
    .map(|(value, (_, tag, _))| match value {
        PyValue::Bool(flag) if tag == "Bool" => PyValue::Int(pyvalue::PyInt::from(i64::from(flag))),
        value => value,
    })
    .collect::<Vec<_>>();
    crate::execution::_duckdb::_placed(&arguments, &facts.uses)
}

/// py: `execution/_sqlite.py:265`: the caller's path as a non-empty `str` without NUL, joined to
/// the working directory of this call when relative (no file is read), or `None`. It is not
/// normalized: a `..` after a symbolic link is resolved with the file.
pub fn _path(value: &Value) -> Option<PyStr> {
    let path = match value {
        Value::Str(path) => path,
        Value::PathLike { fspath, .. } => match &**fspath {
            Value::Str(path) => path,
            _ => return None,
        },
        _ => return None,
    };
    if path.is_empty() || path.code_points().any(|c| c == 0) {
        return None;
    }
    if path.code_points().next() == Some(u32::from('/')) {
        return Some(path.clone());
    }
    // Windows: only whether this is None shows, as `qualified_build` refuses next.
    #[cfg(not(unix))]
    return Some(path.clone());
    #[cfg(unix)]
    {
        // `os.getcwd()` decodes the bytes with the filesystem codec.
        let cwd = std::env::current_dir().ok()?;
        let mut joined = pyvalue::os::fsdecode(cwd.as_os_str());
        if joined.code_points().last() != Some(u32::from('/')) {
            joined.push(u32::from('/'));
        }
        joined.push_pystr(path);
        Some(joined)
    }
}

/// py: `execution/_sqlite.py:279`
/// Defence 9: Linux x86-64 and the measured SQLite build, read from a `:memory:` database
/// before any file opens.
pub fn qualified_build() -> bool {
    // `sys.platform`/`platform.machine()`: the build target here (a wheel runs on its own).
    if !(cfg!(target_os = "linux") && cfg!(target_arch = "x86_64"))
        || patched("_sqlite.platform.machine", "x86_64") != "x86_64"
    {
        return false;
    }
    let build = patched(
        "sqlite.QUALIFIED_SQLITE_BUILD",
        pietto_sql::sql::sqlite::QUALIFIED_SQLITE_BUILD,
    );
    pietto_jobs::_project::project_job_workspace::sqlite_build().is_ok_and(
        |(release, source, options)| {
            release == build.release
                && source == build.source_id
                && options == build.compile_options
        },
    )
}

/// py: `execution/_sqlite.py:306`: the route's request checks after execute()'s shared ones, in
/// order: an unopened attempt, or the first refusal's Failure. `supported` is the composition
/// root's `supported_compatibility()`.
///
/// # Errors
/// The first refusal.
pub fn prepare(
    template: &Template,
    access: &crate::execution::_access::SQLiteFileInput,
    limits: &crate::execution::_access::ExecutionLimits,
    isolation: &Value,
    values: &Value,
    parameters: Option<&[(Value, Value)]>,
    supported: &[CompiledValue],
) -> Result<SQLiteAttempt, Box<Failure>> {
    let refused = |error: &Raised| Box::new(request_failure(error, true));
    let facts = execution_facts(template).map_err(|e| refused(&Raised::from(&e)))?;
    let arguments = _bound(&facts, values, parameters).map_err(|e| refused(&e))?;
    if !matches!(template, Template::SQLite(t) if t.compatibility == supported) {
        return Err(refused(&Raised::new(
            ("pietto._project.project_execution_template", "BindingError"),
            "COMPILED_COMPATIBILITY",
        )));
    }
    let Some(path) = _path(&access.path) else {
        return Err(Box::new(failure(
            "PIE-R1002",
            Some("EXECUTION_ACCESS"),
            None,
            None,
            None,
        )));
    };
    if isolation.text() != Some("stable") {
        return Err(Box::new(failure(
            "PIE-R1002",
            Some("EXECUTION_ISOLATION"),
            None,
            None,
            None,
        )));
    }
    let limits = limits.verified().map_err(|e| refused(&e))?;
    if !qualified_build() {
        return Err(Box::new(failure(
            "PIE-R2002",
            Some("SQLITE_BUILD"),
            None,
            None,
            None,
        )));
    }
    Ok(SQLiteAttempt::new(facts, path, arguments, limits))
}

/// A statement of a rule, and whether it is a query, which relies on its sources' declarations.
#[derive(Debug, Clone)]
pub(crate) struct RuleStatement {
    pub facts: Arc<SQLiteExecutionFacts>,
    pub query: bool,
}

/// The rules of an attempt of `check()`.
pub(crate) type Rules = CheckRun<RuleStatement, Failure>;

/// An unopened attempt of `check()`, or the first refusal's `Failure`, in [`prepare`]'s order. Its
/// facts are of no statement: they hold the columns that the rules read, of each table once.
pub(crate) fn prepare_checks(
    rules: Vec<CheckedRule<RuleStatement>>,
    access: &crate::execution::_access::SQLiteFileInput,
    limits: &crate::execution::_access::ExecutionLimits,
    samples: usize,
) -> Result<SQLiteAttempt, Box<Failure>> {
    let refuse = |code: &str, detail: &str| Box::new(failure(code, Some(detail), None, None, None));
    let path = _path(&access.path).ok_or_else(|| refuse("PIE-R1002", "EXECUTION_ACCESS"))?;
    let limits = (limits.verified()).map_err(|e| Box::new(request_failure(&e, true)))?;
    if !qualified_build() {
        return Err(refuse("PIE-R2002", "SQLITE_BUILD"));
    }
    let mut sources: Vec<SQLiteSourceTable> = Vec::new();
    let statements = rules.iter().flat_map(|rule| {
        let rows = (samples > 0).then_some(&*rule.rows.facts);
        [Some(&*rule.count.facts), rows].into_iter().flatten()
    });
    let relations = statements.clone().map(|facts| facts.relations).max();
    let mut seen = HashSet::new();
    for source in statements.flat_map(|facts| &facts.sources) {
        // Another source can declare the column otherwise.
        let other: Vec<_> = (source.fields.iter())
            .filter(|field| seen.insert((&source.name, *field)))
            .cloned()
            .collect();
        match sources.iter_mut().find(|known| known.name == source.name) {
            Some(known) => known.fields.extend(other),
            None => sources.push(SQLiteSourceTable::clone(source)),
        }
    }
    let facts = Arc::new(SQLiteExecutionFacts {
        sources: sources.into_iter().map(Arc::new).collect(),
        sql: String::new(),
        result: Vec::new(),
        uses: Vec::new(),
        parameters: Vec::new(),
        counts: Vec::new(),
        joined: false,
        relations: relations.unwrap_or_default(),
        recursive_relation: None,
    });
    let mut attempt = SQLiteAttempt::new(facts, path, Vec::new(), limits);
    attempt.checks = Some(Arc::new(CheckRun::new(rules, samples)));
    lock(&attempt.state).checks = true;
    Ok(attempt)
}

/// py: `execution/_sqlite.py:330`
/// Defences 1, 6 and the file limit of 8: the resolved path of a regular file of more than one
/// byte whose -wal, -journal and -shm files, where they exist, are regular files too, and that
/// holds at most `MAX_FILE_BYTES` with its -wal file.
#[cfg(unix)]
pub fn _file(name: &PyStr) -> Result<std::path::PathBuf, ExecutionError> {
    use std::os::unix::fs::MetadataExt;
    let kind = || ExecutionError::new("SQLITE_FILE_TYPE");
    // `os.stat(str)` encodes with the filesystem codec; what it cannot write is a ValueError.
    let name = pyvalue::os::fsencode(name).map_err(|_| kind())?;
    // The caller's string first: canonicalize() would drop a trailing / or /.
    let given = std::fs::metadata(&name).map_err(|_| kind())?;
    let path = std::fs::canonicalize(&name).map_err(|_| kind())?;
    let status = std::fs::metadata(&path).map_err(|_| kind())?;
    // SQLite deletes the -wal file beside an empty database, and takes one byte for none too.
    if (given.dev(), given.ino()) != (status.dev(), status.ino())
        || !status.file_type().is_file()
        || status.len() <= 1
    {
        return Err(kind());
    }
    let mut size = status.len();
    for suffix in ["-wal", "-journal", "-shm"] {
        let mut companion = path.clone().into_os_string();
        companion.push(suffix);
        let companion = match std::fs::metadata(&companion) {
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => continue,
            Err(_) => return Err(kind()),
            Ok(companion) => companion,
        };
        if !companion.file_type().is_file() || (suffix == "-shm" && companion.nlink() != 1) {
            return Err(kind());
        }
        if suffix == "-wal" {
            size += companion.len();
        }
    }
    if size > patched("_sqlite.MAX_FILE_BYTES", MAX_FILE_BYTES).unsigned_abs() {
        return Err(ExecutionError::new("SQLITE_FILE_LIMIT"));
    }
    Ok(path)
}

/// Off unix `qualified_build` refuses every attempt before a file is examined.
#[cfg(not(unix))]
pub fn _file(_name: &PyStr) -> Result<std::path::PathBuf, ExecutionError> {
    Err(ExecutionError::new("SQLITE_FILE_TYPE"))
}

/// `cancel()`'s reply: `{"requested", "sent", "observed", "late"}`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CancelReply {
    pub requested: bool,
    pub sent: bool,
    pub observed: bool,
    pub late: bool,
}

/// The attempt's state: what Python keeps on the instance, read under `_gate` where it is.
pub struct AttemptState {
    /// `self._connection is not None`: its `interrupt()`.
    pub interrupt: Option<rusqlite::InterruptHandle>,
    pub checking: bool,
    /// Whether the attempt runs the rules of `check()`.
    pub checks: bool,
    /// Only while executing the particular query, rule count or sample that owns it.
    pub recursive_relation: Option<&'static str>,
    pub indexes: Vec<String>,
    /// What the view that is being read names; None while no view is.
    pub view: Option<ViewReads>,
    /// The tables below the views, and those views, which the checks look at as they do at a source.
    pub below: BTreeSet<String>,
    /// The sources that are views, once tables of the copy hold their rows.
    pub views: BTreeSet<String>,
    /// The tables of the copy that hold the rows of the views which several of them read.
    pub shared: BTreeSet<String>,
    pub started: Option<std::time::Instant>,
    pub closed: bool,
    pub finalizing: bool,
    pub source: &'static str,
    pub transaction: &'static str,
    pub delivery: &'static str,
    pub cleanup: &'static str,
    pub primary: Option<ExecutionFailure>,
    pub cleanup_errors: Vec<ExecutionFailure>,
    pub terminal: Option<&'static str>,
    pub deadline_expired: bool,
    pub cancel_requested: bool,
    pub cancel_sent: bool,
    pub cancel_observed: bool,
    pub session_id: Option<String>,
    /// The declared fact that the data broke, when a check ended the attempt.
    pub failed_premise: Option<FailedPremise>,
}

/// The tables, views and functions that a view and those below it name, in lower case. The walk that
/// compiles the view fills it, and the authorizer holds the read of its rows to it.
#[derive(Default)]
pub struct ViewReads {
    pub walked: bool,
    pub tables: BTreeSet<String>,
    pub functions: BTreeSet<String>,
    /// The views, and the parts of a WITH, in which these stand: a view of which only the number of
    /// rows is read is named here alone.
    pub within: BTreeSet<String>,
}

/// A view that the attempt reads with one SELECT.
struct ReadView {
    name: String,
    /// The source that a failure names: the view, or one that reads it.
    source: String,
    reads: ViewReads,
    /// The bytes that one of its values can have.
    longest: i64,
    columns: Vec<String>,
    /// Of a view that several others read and that stays one for them, the type and the collation by
    /// which SQLite compares each column.
    compared: Option<Vec<(&'static str, &'static str)>>,
}

type Shared = Arc<std::sync::Mutex<AttemptState>>;

fn lock(state: &Shared) -> std::sync::MutexGuard<'_, AttemptState> {
    state
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
}

/// `ex.ExecutionFailure(phase, kind)`.
pub(crate) fn execution_failure(phase: &str, kind: &str) -> ExecutionFailure {
    ExecutionFailure::ExecutionFailureBase(Arc::new(ExecutionFailureBase {
        phase: phase.to_owned(),
        kind: kind.to_owned(),
        sqlstate: None,
        detail: None,
    }))
}

/// `ex.ExecutionError(word)` as the caller sees it.
pub(crate) fn execution_error(word: &str) -> Box<Raised> {
    Box::new(Raised::from(&PlanRaised::from(ExecutionError::new(word))))
}

/// A `sqlite3` exception as the caller sees it (`MemoryError` is the builtin).
fn sqlite_raised(error: pietto_drivers::sqlite::SqliteError) -> Box<Raised> {
    let module = if error.class == "MemoryError" {
        "builtins"
    } else {
        "sqlite3"
    };
    let mut raised = Raised::new((module, error.class), &error.message);
    raised.sqlite_errorcode = error.sqlite_errorcode.map(i64::from);
    Box::new(raised)
}

/// An `INTEGER` that SQLite returned.
fn whole(value: &pietto_drivers::Value) -> Option<i64> {
    match value {
        pietto_drivers::Value::Int(n) => n.decimal_unlimited().parse().ok(),
        _ => None,
    }
}

/// `cancel(deadline=...)` over the shared state (the progress handler calls it too).
fn cancel_state(state: &Shared, deadline: bool) -> CancelReply {
    let mut s = lock(state);
    if s.terminal.is_some() || s.closed || s.finalizing {
        return CancelReply {
            requested: false,
            sent: false,
            observed: false,
            late: true,
        };
    }
    s.terminal = Some(if deadline { "DEADLINE" } else { "CANCELLED" });
    s.deadline_expired = deadline;
    s.cancel_requested = true;
    // Stops a running statement; the progress handler and the checkpoints stop one that starts
    // later.
    if let Some(interrupt) = &s.interrupt {
        interrupt.interrupt();
        s.cancel_sent = true;
    }
    CancelReply {
        requested: true,
        sent: s.cancel_sent,
        observed: s.cancel_observed,
        late: false,
    }
}

fn expired(state: &AttemptState, seconds: f64) -> bool {
    state
        .started
        .is_some_and(|started| started.elapsed().as_secs_f64() >= seconds)
}

/// `self._expired()` over the shared state (the progress handler holds no `self`); a test's
/// `SQLiteAttempt._expired` replacement (feature `forge-hooks`) answers instead.
fn late(state: &Shared, seconds: f64) -> bool {
    #[cfg(feature = "forge-hooks")]
    if let Some(replacement) =
        pietto_emit::_project::forge_hooks::hook::<fn(&Shared) -> bool>("SQLiteAttempt._expired")
    {
        return replacement(state);
    }
    expired(&lock(state), seconds)
}

/// `Path.as_uri()` of an absolute path: `file://` and its bytes percent-encoded but for
/// letters, digits and `_.-~/`.
#[cfg(unix)]
fn as_uri(path: &std::path::Path) -> String {
    use std::os::unix::ffi::OsStrExt;
    let mut uri = String::from("file://");
    for &byte in path.as_os_str().as_bytes() {
        if byte.is_ascii_alphanumeric() || b"_.-~/".contains(&byte) {
            uri.push(char::from(byte));
        } else {
            uri.push_str(&format!("%{byte:02X}"));
        }
    }
    uri
}

/// Off unix `qualified_build` refuses every attempt before a database opens.
#[cfg(not(unix))]
fn as_uri(path: &std::path::Path) -> String {
    format!("file://{}", path.display())
}

/// py: `execution/_sqlite.py:371`
/// One attempt: one read-only connection to the caller's file and one read transaction, opened
/// when the handle is first entered, which check each source, run the compiled statement, read
/// its whole result, or a `joined` one's up to the batch that crosses the limits, commit and
/// close before the first batch. Nothing is pooled, cached or reused.
pub struct SQLiteAttempt {
    pub facts: Arc<SQLiteExecutionFacts>,
    pub _path: PyStr,
    pub _arguments: Vec<PyValue>,
    pub limits: pietto_exec::_project::project_execution::ExecutionLimits,
    pub attempt: String,
    /// `_gate` and the instance state.
    pub state: Shared,
    _connection: std::sync::Mutex<Option<pietto_drivers::sqlite::Connection>>,
    pub _batches: std::sync::Mutex<Option<DuckDBBatches>>,
    /// The rules that an attempt of `check()` runs in place of the statement of `facts`, whose
    /// sources are then those of every rule.
    pub(crate) checks: Option<Arc<Rules>>,
}
impl std::fmt::Debug for SQLiteAttempt {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("SQLiteAttempt")
            .field("attempt", &self.attempt)
            .finish_non_exhaustive()
    }
}
pyvalue::identity_eq!(SQLiteAttempt);
impl SQLiteAttempt {
    /// py: line 379
    #[must_use]
    pub fn new(
        facts: Arc<SQLiteExecutionFacts>,
        path: PyStr,
        arguments: Vec<PyValue>,
        limits: pietto_exec::_project::project_execution::ExecutionLimits,
    ) -> Self {
        Self {
            facts,
            _path: path,
            _arguments: arguments,
            limits,
            attempt: pietto_jobs::_project::project_job_workspace::uuid4_hex(),
            state: Arc::new(std::sync::Mutex::new(AttemptState {
                interrupt: None,
                checking: true,
                checks: false,
                recursive_relation: None,
                indexes: vec![],
                view: None,
                below: BTreeSet::new(),
                views: BTreeSet::new(),
                shared: BTreeSet::new(),
                started: None,
                closed: false,
                finalizing: false,
                source: "NOT_STARTED",
                transaction: "NOT_STARTED",
                delivery: "NOT_STARTED",
                cleanup: "NOT_STARTED",
                primary: None,
                cleanup_errors: vec![],
                terminal: None,
                deadline_expired: false,
                cancel_requested: false,
                cancel_sent: false,
                cancel_observed: false,
                session_id: None,
                failed_premise: None,
            })),
            _connection: std::sync::Mutex::new(None),
            _batches: std::sync::Mutex::new(None),
            checks: None,
        }
    }
    fn batches(&self) -> std::sync::MutexGuard<'_, Option<DuckDBBatches>> {
        (self._batches.lock()).unwrap_or_else(std::sync::PoisonError::into_inner)
    }
    /// py: line 402: the schema of every batch, from the compiled result; no I/O.
    ///
    /// # Errors
    /// `KeyError` for a storage kind without an Arrow type.
    pub fn schema(&self) -> Result<SchemaRef, Box<Raised>> {
        pinned().map_err(|error| Box::new(Raised::from(&error)))?;
        result_schema(&self.facts.result)
    }
    /// py: line 408
    pub fn _claim_terminal(&self, terminal: &'static str) -> bool {
        let mut s = lock(&self.state);
        if s.terminal.is_some() || s.closed || s.finalizing {
            return false;
        }
        s.terminal = Some(terminal);
        true
    }
    /// py: line 415
    pub fn _expired(&self) -> bool {
        late(&self.state, self.limits.seconds)
    }
    /// py: line 418
    ///
    /// # Errors
    /// `EXECUTION_CANCELED`, or `TimeoutError("EXECUTION_DEADLINE")`.
    pub fn _checkpoint(&self) -> Result<(), Box<Raised>> {
        // Test seam: a spy that Python's tests wrap around the real check.
        #[cfg(feature = "forge-hooks")]
        if let Some(spy) =
            pietto_emit::_project::forge_hooks::hook::<fn(&Self)>("SQLiteAttempt._checkpoint")
        {
            spy(self);
        }
        let (requested, deadline) = {
            let s = lock(&self.state);
            (s.cancel_requested, s.deadline_expired)
        };
        if requested && !deadline {
            return Err(execution_error("EXECUTION_CANCELED"));
        }
        if deadline || self._expired() {
            cancel_state(&self.state, true);
            lock(&self.state).deadline_expired = true;
            return Err(Box::new(Raised::new(
                ("builtins", "TimeoutError"),
                "EXECUTION_DEADLINE",
            )));
        }
        Ok(())
    }
    /// py: line 426: SQLite's progress handler, `true` interrupts the running statement.
    fn _progress(state: &Shared, seconds: f64) -> bool {
        // The guard is released before `late` locks the state again.
        let requested = lock(state).cancel_requested;
        if !requested && late(state, seconds) {
            cancel_state(state, true);
        }
        lock(state).cancel_requested
    }
    /// py: line 433: Defence 3, allow or `SQLITE_DENY`, never `SQLITE_IGNORE`.
    #[deny(clippy::panic, clippy::unwrap_used, clippy::expect_used)]
    pub fn _authorize(
        state: &Shared,
        facts: &SQLiteExecutionFacts,
        call: &pietto_drivers::sqlite::AuthCall<'_>,
    ) -> bool {
        use rusqlite::ffi;
        let sources = &facts.sources;
        let (first, second, database) = (call.arg1, call.arg2, call.database);
        let mut guard = lock(state);
        let s = &mut *guard;
        if let Some(view) = &mut s.view {
            (view.within).extend(call.inner.map(str::to_ascii_lowercase));
            let (names, name) = match call.action {
                ffi::SQLITE_SELECT | ffi::SQLITE_RECURSIVE => return true,
                // A WITH or a subquery of the view: a name of the file comes with its database.
                ffi::SQLITE_READ if database.is_none() => return second == Some(""),
                ffi::SQLITE_READ => (&mut view.tables, first),
                ffi::SQLITE_FUNCTION => (&mut view.functions, second),
                _ => return false,
            };
            // SQLite gives a table's own name, or the one that the view writes in another case.
            let Some(name) = name.map(str::to_ascii_lowercase) else {
                return false;
            };
            if view.walked {
                return names.contains(&name)
                    || (call.action == ffi::SQLITE_READ && s.shared.contains(&name));
            }
            names.insert(name);
            return true;
        }
        // SQLite reports the compound's SELECTs and recursion under its local name, and a source
        // that its anchor or step reads by the rowid alone, an INTEGER PRIMARY KEY, as one of
        // which only the rows are read. The column went through the ordinary source checks.
        if call.inner.is_some() && call.inner == s.recursive_relation {
            return !s.checking
                && match call.action {
                    ffi::SQLITE_SELECT | ffi::SQLITE_RECURSIVE => {
                        first.is_none() && second.is_none() && database.is_none()
                    }
                    ffi::SQLITE_READ => {
                        second == Some("")
                            && database == Some("main")
                            && sources.iter().any(|t| first == Some(t.name.as_str()))
                    }
                    _ => false,
                };
        }
        let recursion = s.recursive_relation.filter(|_| !s.checking);
        drop(guard); // the rest locks the state again
        // SQLite names a relation of the statement where it compiles one and where it reads only
        // the rows of one, the recursion included. In the statement such a name hides a view's.
        let relation = |name: &str| (0..facts.relations).any(|n| name == format!("q{n}"));
        if call.inner.is_some_and(|name| !relation(name)) {
            return false;
        }
        let below = |name: Option<&str>| {
            let s = lock(state);
            s.checking && name.is_some_and(|name| s.below.contains(name))
        };
        match call.action {
            ffi::SQLITE_READ
                if second == Some("")
                    && database.is_none()
                    && first.is_some_and(|name| relation(name) || recursion == Some(name)) =>
            {
                true
            }
            // The number of rows of a table below a view, and the texts of the views.
            ffi::SQLITE_READ if second == Some("") && below(first) => true,
            ffi::SQLITE_READ if first == Some("sqlite_master") => {
                let s = lock(state);
                s.checking && !s.below.is_empty()
            }
            ffi::SQLITE_READ => sources.iter().any(|source| {
                first == Some(source.name.as_str())
                    && ((second == Some("") && matches!(database, Some("main") | None))
                        || (database == Some("main")
                            && source
                                .fields
                                .iter()
                                .any(|f| second == Some(f.column.as_str()))))
            }),
            ffi::SQLITE_SELECT => first.is_none() && second.is_none(),
            ffi::SQLITE_FUNCTION => {
                let checks = lock(state).checks;
                first.is_none()
                    && second
                        .is_some_and(|name| CALLS.contains(name) || (checks && name == CHECK_CALL))
            }
            ffi::SQLITE_PRAGMA => {
                let s = lock(state);
                s.checking
                    && if first == Some("index_xinfo") {
                        second.is_some_and(|name| s.indexes.iter().any(|i| i == name))
                    } else {
                        match PRAGMAS.iter().find(|(name, _)| first == Some(*name)) {
                            None => false,
                            Some((_, true)) => {
                                sources.iter().any(|t| second == Some(t.name.as_str()))
                                    || second.is_some_and(|name| s.below.contains(name))
                            }
                            Some((_, false)) => second.is_none(),
                        }
                    }
            }
            ffi::SQLITE_TRANSACTION => matches!(first, Some("BEGIN" | "COMMIT" | "ROLLBACK")),
            _ => false,
        }
    }
    /// py: line 477: Defences 1 to 3 and 7, then the snapshot.
    fn _session(
        &self,
        path: &std::path::Path,
        held: pietto_drivers::in_process::Held,
    ) -> Result<(), Box<Raised>> {
        let mut connection =
            pietto_drivers::sqlite::Connection::connect(&(as_uri(path) + "?mode=ro"))
                .map_err(sqlite_raised)?;
        connection.hold(held);
        let interrupt = connection.interrupt_handle().map_err(sqlite_raised)?;
        let mut slot = self
            ._connection
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        lock(&self.state).interrupt = Some(interrupt);
        self._settle(slot.insert(connection), false)?;
        lock(&self.state).session_id = Some(self.attempt.clone());
        Ok(())
    }
    /// Has SQLite look at the deadline and at `cancel()` after so many `steps` of a statement.
    fn _look(
        &self,
        connection: &pietto_drivers::sqlite::Connection,
        steps: i64,
    ) -> Result<(), Box<Raised>> {
        let (state, seconds) = (self.state.clone(), self.limits.seconds);
        connection
            .set_progress_handler(
                Some(Box::new(move || Self::_progress(&state, seconds))),
                i32::try_from(steps).unwrap_or(i32::MAX),
            )
            .map_err(sqlite_raised)
    }
    /// The settings of a connection to the file, or to its `copy` in memory, each read back, then
    /// the limits, the authorizer and the snapshot.
    fn _settle(
        &self,
        connection: &pietto_drivers::sqlite::Connection,
        copy: bool,
    ) -> Result<(), Box<Raised>> {
        use pietto_drivers::Value as Sql;
        use pietto_drivers::sqlite::Config;
        let options = [
            (Config::Defensive, true),
            (Config::TrustedSchema, false),
            (Config::EnableLoadExtension, false),
        ];
        for (option, value) in options {
            connection.setconfig(option, value).map_err(sqlite_raised)?;
        }
        let session = connection.session().map_err(sqlite_raised)?;
        let mut pragmas = vec![("cell_size_check", 1), ("query_only", 1)];
        pragmas.push(match copy {
            false => ("mmap_size", 0), // memory has no such setting
            // Without it the integrity check runs a CHECK of the file, which SQLite leaves out on a
            // connection that cannot write.
            true => ("ignore_check_constraints", 1),
        });
        for &(pragma, value) in &pragmas {
            session
                .execute(&format!("PRAGMA {pragma} = {value}"), &[], |_| ())
                .map_err(sqlite_raised)?;
        }
        // Test seam: Python's tests connect through a `sqlite3.connect` factory whose connection
        // ignores a setting or records the session; the spy sees the session before the read-back.
        #[cfg(feature = "forge-hooks")]
        if let Some(spy) = pietto_emit::_project::forge_hooks::hook::<
            fn(&pietto_drivers::sqlite::Connection),
        >("_sqlite.sqlite3.connect")
        {
            spy(connection);
        }
        for (option, value) in options {
            if connection.getconfig(option).map_err(sqlite_raised)? != value {
                return Err(execution_error("SQLITE_SESSION_CONTEXT"));
            }
        }
        for (pragma, value) in pragmas {
            let rows = session
                .fetchall(&format!("PRAGMA {pragma}"), &[])
                .map_err(sqlite_raised)?;
            if rows != [vec![Sql::Int(pyvalue::PyInt::from(value))]] {
                return Err(execution_error("SQLITE_SESSION_CONTEXT"));
            }
        }
        self._look(
            connection,
            patched("_sqlite.PROGRESS_STEPS", PROGRESS_STEPS),
        )?;
        self._checkpoint()?;
        session
            .execute("PRAGMA busy_timeout = 100", &[], |_| ())
            .map_err(sqlite_raised)?;
        let (state, facts) = (self.state.clone(), self.facts.clone());
        connection
            .set_authorizer(Some(Box::new(move |call| {
                Self::_authorize(&state, &facts, call)
            })))
            .map_err(sqlite_raised)?;
        session
            .execute("BEGIN", &[], |_| ())
            .map_err(sqlite_raised)?;
        lock(&self.state).transaction = "UNKNOWN";
        // The first read opens the read transaction, so the checks and the statement below see
        // one snapshot of schema and data. It alone can meet another process's lock, and waits for
        // it in steps of the busy timeout, in which SQLite looks at no cancel.
        while let Err(error) = session.fetchall("PRAGMA schema_version", &[]) {
            if error.sqlite_errorcode.is_none_or(|code| code & 0xFF != 5) || self._expired() {
                return Err(sqlite_raised(error));
            }
            if lock(&self.state).cancel_requested {
                return Err(execution_error("EXECUTION_CANCELED"));
            }
        }
        Ok(())
    }
    /// Reads each source that is a view, once, and puts its rows under its name into a copy of the
    /// file in memory, where the checks and the statement then find a table. Each of them would
    /// read the view again, and SQLite can give another reader other rows of a LIMIT, a window or
    /// a column beside GROUP BY: the checks would prove rows that the statement does not read. For
    /// the same reason a view that several of them read is read once, before them.
    fn _views(&self) -> Result<(), Box<Raised>> {
        let (mut shared, mut views) = (vec![], Vec::<ReadView>::new());
        {
            let slot = (self._connection.lock()).unwrap_or_else(std::sync::PoisonError::into_inner);
            let connection =
                (slot.as_ref()).ok_or_else(|| execution_error("EXECUTION_CANCELED"))?;
            let session = connection.session().map_err(sqlite_raised)?;
            // The tables below the views, each with the first view that reads it, and the views
            // with all that read them, themselves among these.
            let mut below = std::collections::BTreeMap::new();
            let mut readers = std::collections::BTreeMap::<String, Vec<&str>>::new();
            for source in &self.facts.sources {
                if self._listed(&session, &source.name)? != Some((source.name.clone(), "view")) {
                    continue;
                }
                // The rules of a check() can name one column in several ways.
                let mut named = BTreeSet::new();
                let columns = (source.fields.iter().map(|field| field.column.clone()))
                    .filter(|column| named.insert(column.clone()));
                // Two sources over one view are one read, of the columns of both.
                if let Some(view) = views.iter_mut().find(|view| view.name == source.name) {
                    let read = &mut view.columns;
                    let columns: Vec<_> = columns.filter(|name| !read.contains(name)).collect();
                    read.extend(columns);
                } else {
                    let (mut view, _, names, tables) =
                        self._check_view(connection, &source.name, &source.name)?;
                    for table in tables {
                        below.entry(table).or_insert(source.name.as_str());
                    }
                    for name in names {
                        readers.entry(name).or_default().push(&source.name);
                    }
                    view.columns = columns.collect();
                    views.push(view);
                }
                self._check_columns(&session, source, true)?;
            }
            if views.is_empty() {
                return Ok(());
            }
            // A source that is a table has its own turn.
            below.retain(|name, _| self.facts.sources.iter().all(|source| source.name != *name));
            for (name, view) in below {
                let (fields, keys) = (vec![], vec![]);
                let table = SQLiteSourceTable { name, fields, keys };
                self._check_source(&session, &table).inspect_err(|error| {
                    // The failure names the source, and its text the table.
                    if let Some(why) = sqlite_explanation(&project("PIE-R2007", &error.text)) {
                        let why = format!("the view reads the table {:?}: {why}", table.name);
                        self._name_view(view, None, &why);
                    }
                })?;
            }
            for (name, readers) in &readers {
                if let [reader, _, ..] = readers[..] {
                    shared.extend(self._shared(connection, name, reader)?);
                }
            }
        }
        let mut full = None;
        // A view that reads another reads all that this one does, and it.
        shared.sort_by_key(|view: &ReadView| view.reads.tables.len());
        for view in shared {
            self._keep(vec![view], &mut full)?;
        }
        self._keep(views, &mut full)
    }
    /// The view `name`, which several sources read, `source` among them, if SQLite may give them
    /// other rows of it.
    fn _shared(
        &self,
        connection: &pietto_drivers::sqlite::Connection,
        name: &str,
        source: &str,
    ) -> Result<Option<ReadView>, Box<Raised>> {
        use pietto_drivers::Value as Sql;
        use pietto_emit::_project::project_sqlite_sql::quoted;
        let session = connection.session().map_err(sqlite_raised)?;
        let (mut view, chooses, ..) = self._check_view(connection, name, source)?;
        if !chooses {
            return Ok(None);
        }
        let fetch = |sql: &str| session.fetchall(sql, &[]).map_err(sqlite_raised);
        let mut types = vec![];
        for row in fetch(&format!("PRAGMA table_xinfo({})", quoted(name)))? {
            let [_, Sql::Str(column), Sql::Str(declared), ..] = &row[..] else {
                return Err(execution_error("SQLITE_SESSION_CONTEXT"));
            };
            view.columns.push(
                column
                    .as_str()
                    .ok_or_else(|| execution_error("SQLITE_SESSION_CONTEXT"))?
                    .to_owned(),
            );
            // SQLite compares by the kind of the type, gives a whole number in a column of type REAL
            // as a REAL, and has no type for a computed column.
            types.push(match declared.as_str() {
                None => return Err(execution_error("SQLITE_SESSION_CONTEXT")),
                Some("") => "",
                Some(declared) => match affinity(declared) {
                    Affinity::Integer => "INTEGER",
                    Affinity::Text => "TEXT",
                    Affinity::Blob => "BLOB",
                    Affinity::Real => "REAL",
                    Affinity::Numeric => "NUM",
                },
            });
        }
        // SQLite names no collation of a view's column, so each compares a text of this statement,
        // which reads no row of the view.
        let equal: Vec<_> = (view.columns.iter().map(|column| quoted(column)))
            .map(|column| format!("({column} = 'A') + 2 * ({column} = 'a ')"))
            .collect();
        let sql = format!(
            "SELECT {} FROM (SELECT * FROM `main`.{} WHERE 0 UNION ALL SELECT {})",
            equal.join(", "),
            quoted(name),
            vec!["'a'"; types.len()].join(", ")
        );
        view.reads.walked = true;
        lock(&self.state).view = Some(view.reads);
        let equal = fetch(&sql);
        view.reads = lock(&self.state)
            .view
            .take()
            .ok_or_else(|| execution_error("SQLITE_SESSION_CONTEXT"))?;
        let compared: Vec<_> = (types.into_iter())
            .zip(equal?.first().into_iter().flatten())
            .map(|(kind, equal)| {
                Some(match whole(equal) {
                    Some(1) => (kind, "NOCASE"),
                    Some(2) => (kind, "RTRIM"),
                    Some(0) => (kind, "BINARY"),
                    _ => return None,
                })
            })
            .collect::<Option<_>>()
            .ok_or_else(|| execution_error("SQLITE_SESSION_CONTEXT"))?;
        if compared.len() != view.columns.len() {
            return Err(execution_error("SQLITE_SESSION_CONTEXT"));
        }
        view.compared = Some(compared);
        Ok(Some(view))
    }
    /// Puts the rows of each of the `views` into a copy of the database, which then takes the place
    /// of the connection. All copies together have at most `full` pages.
    fn _keep(&self, views: Vec<ReadView>, full: &mut Option<i64>) -> Result<(), Box<Raised>> {
        let slot = || (self._connection.lock()).unwrap_or_else(std::sync::PoisonError::into_inner);
        let copy = {
            let slot = slot();
            let connection =
                (slot.as_ref()).ok_or_else(|| execution_error("EXECUTION_CANCELED"))?;
            let copy = connection.copy().map_err(sqlite_raised)?;
            self._rows(connection, &copy, views, full)?;
            copy
        };
        self._disconnect();
        if !lock(&self.state).cleanup_errors.is_empty() {
            return Err(execution_error("EXECUTION_FINALIZATION"));
        }
        let interrupt = copy.interrupt_handle().map_err(sqlite_raised)?;
        let mut slot = slot();
        lock(&self.state).interrupt = Some(interrupt);
        self._settle(slot.insert(copy), true)
    }
    /// The rows of each view of `connection`, in tables of `copy` that have no types, since SQLite
    /// would convert a value to the type of its column. A table has the view's name; for one that
    /// others still read, a view of the name stands over it, whose columns compare as before.
    fn _rows(
        &self,
        connection: &pietto_drivers::sqlite::Connection,
        copy: &pietto_drivers::sqlite::Connection,
        views: Vec<ReadView>,
        full: &mut Option<i64>,
    ) -> Result<(), Box<Raised>> {
        use pietto_drivers::Value as Sql;
        use pietto_emit::_project::project_sqlite_sql::quoted;
        let session = copy.session().map_err(sqlite_raised)?;
        let run = |sql: &str| session.fetchall(sql, &[]).map_err(sqlite_raised);
        let number = |sql: &str| -> Result<Option<i64>, Box<Raised>> {
            Ok(run(sql)?.first().and_then(|row| whole(row.first()?)))
        };
        // As many bytes again as a file may have, which SQLITE_FULL ends.
        let most = patched("_sqlite.MAX_FILE_BYTES", MAX_FILE_BYTES);
        if full.is_none() {
            let (pages, size) = (number("PRAGMA page_count")?, number("PRAGMA page_size")?);
            *full = pages
                .zip(size)
                .and_then(|(n, size)| Some(n + most.checked_div(size)?));
        }
        let Some(pages) = full else {
            return Err(execution_error("SQLITE_SESSION_CONTEXT"));
        };
        run(&format!("PRAGMA max_page_count = {pages}"))?;
        self._look(connection, VIEW_PROGRESS_STEPS)?;
        run("BEGIN")?;
        let mut taken: BTreeSet<String> = (run("SELECT lower(name) FROM `main`.sqlite_master")?)
            .iter()
            .flatten()
            .filter_map(|name| match name {
                Sql::Str(name) => name.as_str().map(str::to_owned),
                _ => None,
            })
            .collect();
        if views.iter().all(|view| view.compared.is_none()) {
            // The last views are read from `connection`, which keeps these.
            let shared = lock(&self.state).shared.clone();
            for table in &shared {
                run(&format!("DROP TABLE `main`.{}", quoted(table)))?;
            }
        }
        for view in views {
            let name = quoted(&view.name);
            let listed = |columns: &[String]| columns.join(", ");
            let columns: Vec<_> = view.columns.iter().map(|name| quoted(name)).collect();
            run(&format!("DROP VIEW `main`.{name}"))?;
            let (table, kept) = match &view.compared {
                None => (view.name.clone(), columns.clone()),
                Some(_) => {
                    let mut free = (0..).map(|at| format!("pietto_{at}"));
                    let table = free
                        .find(|name| !taken.contains(name))
                        .ok_or_else(|| execution_error("SQLITE_SESSION_CONTEXT"))?;
                    taken.insert(table.clone());
                    (
                        table,
                        (0..columns.len()).map(|at| format!("c{at}")).collect(),
                    )
                }
            };
            let into = quoted(&table);
            // A statement that only counts rows reads no column.
            let (read, kept) = if columns.is_empty() {
                ("1".to_owned(), vec!["x".to_owned()])
            } else {
                (listed(&columns), kept)
            };
            run(&format!("CREATE TABLE `main`.{into} ({})", listed(&kept)))?;
            let select = format!("SELECT {read} FROM `main`.{name}");
            let marks = vec!["?"; kept.len()].join(", ");
            let insert = format!("INSERT INTO `main`.{into} VALUES ({marks})");
            let longest = i32::try_from(view.longest).unwrap_or(i32::MAX);
            connection.limit_length(longest).map_err(sqlite_raised)?;
            let source = view.compared.is_none();
            lock(&self.state).view = Some(ViewReads {
                walked: true,
                ..view.reads
            });
            let (mut rows, mut ended) = (0_i64, None);
            let read = connection.rows_into(&select, copy, &insert, source, || {
                rows += 1;
                if source && rows > patched("_sqlite.MAX_SOURCE_ROWS", MAX_SOURCE_ROWS) {
                    let subject = PremiseSubject::Relation;
                    ended = Some(self._fail("SQLITE_SOURCE_LIMIT", &view.source, subject, None));
                } else if rows % FETCH_ROWS == 0 {
                    ended = self._checkpoint().err();
                }
                ended.is_none()
            });
            lock(&self.state).view = None;
            read.map_err(|error| match error.sqlite_errorcode.map(|code| code & 0xFF) {
                // SQLITE_FULL and SQLITE_TOOBIG
                Some(13) => {
                    self._view_error("SQLITE_SOURCE_VIEW_BYTES", &view.source, None, VIEW_BYTES)
                }
                Some(18) => {
                    let why = format!(
                        "the view, or a view below it, reads or computes a value, or a row that it \
                         sorts, of more than {} bytes, the most for a view with so many columns \
                         and calls: read the tables below the view, or a view without the long \
                         values",
                        view.longest
                    );
                    self._view_error("SQLITE_SOURCE_VIEW_BYTES", &view.source, None, &why)
                }
                code => {
                    // Not the end that the deadline or a cancel makes.
                    if code != Some(9) {
                        self._name_view(&view.source, None, VIEW_FAILED);
                    }
                    sqlite_raised(error)
                }
            })?;
            if let Some(error) = ended {
                return Err(error);
            }
            let Some(compared) = view.compared else {
                lock(&self.state).views.insert(view.name);
                continue;
            };
            // The values stay as they are: SQLite converts one only when it writes it.
            let typed: Vec<_> = (kept.iter().zip(&compared))
                .map(|(column, (kind, collation))| format!("{column} {kind} COLLATE {collation}"))
                .collect();
            let made = format!("CREATE TABLE {into} ({})", listed(&typed));
            // Only the private copy. This gives the stored columns their comparison affinities
            // after inserting, without converting a single value. The SQL uses only our own names.
            run("PRAGMA writable_schema = ON")?;
            let change = "UPDATE `main`.sqlite_master SET sql = ? WHERE name = ?";
            (session.fetchall(change, &[Sql::Str(made.into()), Sql::Str((&*table).into())]))
                .map_err(sqlite_raised)?;
            run("PRAGMA writable_schema = RESET")?;
            // `+` takes the type from a column, which is what a computed one has.
            let shown: Vec<_> = (kept.iter().zip(&compared))
                .map(|(column, (kind, _))| match *kind {
                    "" => format!("+{column}"),
                    _ => column.clone(),
                })
                .collect();
            let (names, shown) = (listed(&columns), listed(&shown));
            run(&format!(
                "CREATE VIEW `main`.{name} ({names}) AS SELECT {shown} FROM {into}"
            ))?;
            lock(&self.state).shared.insert(table);
        }
        run("COMMIT").map(drop)
    }
    /// The name and the type that the main schema lists for `name`, in whatever letter case.
    fn _listed(
        &self,
        session: &pietto_drivers::sqlite::Session<'_>,
        name: &str,
    ) -> Result<Option<(String, &'static str)>, Box<Raised>> {
        use pietto_drivers::Value as Sql;
        use pietto_emit::_project::project_sqlite_sql::quoted;
        let sql = format!("PRAGMA table_list({})", quoted(name));
        let listed = session.fetchall(&sql, &[]).map_err(sqlite_raised)?;
        let text = |value: &Sql| match value {
            Sql::Str(text) => text.as_str().map(str::to_owned),
            _ => None,
        };
        Ok(listed.first().and_then(|row| {
            let kind = match text(row.get(2)?)?.as_str() {
                "table" => "table",
                "view" => "view",
                _ => "other",
            };
            Some((text(row.get(1)?)?, kind))
        }))
    }
    /// Names the source `view` as the one at fault, or one below it: `why` stands in the error text.
    fn _name_view(&self, view: &str, function: Option<&str>, why: &str) {
        lock(&self.state).failed_premise = Some(FailedPremise {
            view: Some(Box::new(RefusedView {
                function: function.map(str::to_owned),
                explanation: Some(why.to_owned()),
            })),
            ..FailedPremise::new("main", view, PremiseSubject::Relation)
        });
    }
    /// The refusal `label` of the source `view`, or of one below it.
    fn _view_error(
        &self,
        label: &str,
        view: &str,
        function: Option<&str>,
        why: &str,
    ) -> Box<Raised> {
        self._name_view(view, function, why);
        execution_error(label)
    }
    /// The [`tokens`] of the text of the view `name`.
    fn _text(
        &self,
        session: &pietto_drivers::sqlite::Session<'_>,
        name: &str,
    ) -> Result<Vec<(char, String)>, Box<Raised>> {
        use pietto_drivers::Value as Sql;
        let sql = "SELECT sql FROM `main`.sqlite_master WHERE type = 'view' AND name = ?";
        let rows = session.fetchall(sql, &[Sql::Str(name.into())]);
        match rows
            .map_err(sqlite_raised)?
            .first()
            .and_then(|row| row.first())
        {
            Some(Sql::Str(text)) if text.as_str().is_some() => {
                Ok(tokens(text.as_str().unwrap_or_default()))
            }
            _ => Err(execution_error("SQLITE_SESSION_CONTEXT")),
        }
    }
    /// Compiles the view `name` without a read of a row. Each function that it calls must be
    /// SQLite's own and follow from the rows alone, and each table that it reads pass the checks of
    /// a source, which the caller sees to. SQLite's authorizer gives the names of each view below it
    /// with its own. Beside the view: whether SQLite may give two readers other rows of it, the names
    /// of the views, with its own, and those of the tables. A failure names `source`.
    fn _check_view(
        &self,
        connection: &pietto_drivers::sqlite::Connection,
        name: &str,
        source: &str,
    ) -> Result<(ReadView, bool, BTreeSet<String>, BTreeSet<String>), Box<Raised>> {
        use pietto_drivers::Value as Sql;
        use pietto_emit::_project::project_sqlite_sql::quoted;
        let call = |function: &str, why| {
            self._view_error("SQLITE_SOURCE_VIEW_CALL", source, Some(function), why)
        };
        let form = |function: Option<&str>, why: &str| {
            self._view_error("SQLITE_SOURCE_VIEW_EXPRESSION", source, function, why)
        };
        // A session of its own: SQLite asks the authorizer when it compiles the view, not when a
        // session has kept the statement.
        let session = &connection.session().map_err(sqlite_raised)?;
        let functions = session
            .fetchall("PRAGMA function_list", &[])
            .map_err(sqlite_raised)?;
        lock(&self.state).view = Some(ViewReads::default());
        let sql = format!("EXPLAIN SELECT * FROM `main`.{}", quoted(name));
        let walked = session.fetchall(&sql, &[]);
        let mut reads = lock(&self.state)
            .view
            .take()
            .ok_or_else(|| execution_error("SQLITE_SESSION_CONTEXT"))?;
        let steps = walked.map_err(|error| {
            if error.sqlite_errorcode != Some(1) {
                return sqlite_raised(error);
            }
            let text = error.message.as_str();
            let unsafe_use = text.strip_prefix("unsafe use of ");
            let called = (text.strip_prefix("no such function: "))
                .or_else(|| unsafe_use?.strip_suffix("()"));
            let table = unsafe_use
                .and_then(|text| text.strip_prefix("virtual table \"")?.strip_suffix('"'));
            match (called, table) {
                (Some(function), _) => call(function, VIEW_FOREIGN),
                (_, Some(table)) => form(Some(table), VIEW_TABLE),
                _ => form(None, VIEW_BROKEN),
            }
        })?;
        // name, builtin, type, enc, narg, flags
        let is = |value: &Sql, want: &str| matches!(value, Sql::Str(s) if s.as_str() == Some(want));
        let mut aggregates = false;
        for function in &reads.functions {
            let mut forms = functions
                .iter()
                .filter(|row| is(&row[0], function))
                .peekable();
            if forms.peek().is_none() || forms.clone().any(|row| whole(&row[1]) != Some(1)) {
                return Err(call(function, VIEW_FOREIGN));
            }
            // An aggregate or a window function reads rows, and SQLite does not flag it.
            let mut follows = |row: &Vec<Sql>| {
                aggregates |= !is(&row[2], "s");
                !is(&row[2], "s") || whole(&row[5]).is_some_and(|flags| flags & DETERMINISTIC != 0)
            };
            if !forms.all(&mut follows) {
                return Err(call(function, VIEW_OWN_VALUE));
            }
        }
        let (mut views, mut tables) = (BTreeSet::from([name.to_owned()]), BTreeSet::new());
        {
            let below = &mut lock(&self.state).below;
            let names = reads.tables.iter().chain(&reads.within).chain(&views);
            below.extend(names.cloned());
        }
        for table in &reads.tables {
            let listed = self._listed(session, table)?;
            match listed.filter(|(name, _)| !name.starts_with("sqlite_")) {
                None => return Err(form(Some(table), VIEW_TABLE)),
                Some((name, "view")) => views.insert(name),
                Some((name, _)) => tables.insert(name),
            };
        }
        lock(&self.state).below.extend(tables.iter().cloned());
        let mut texts = vec![self._text(session, name)?];
        let chooses = aggregates || may_choose(&texts[0]);
        for view in views.iter().filter(|view| *view != name) {
            texts.push(self._text(session, view)?);
        }
        // For a count or EXISTS the authorizer can give just the enclosing name, which can
        // also be a part of a WITH. Look at all the enclosing texts before resolving any of them.
        let mut counted = vec![];
        for name in reads.within.difference(&reads.tables) {
            if let Some((view, "view")) = self._listed(session, name)? {
                counted.push((name.clone(), self._text(session, &view)?, view));
            }
        }
        let known = texts.len();
        for (name, text, view) in &counted {
            let others = counted.iter().filter(|other| other.0 != *name);
            let mut above = texts[..known].iter().chain(others.map(|other| &other.1));
            let qualified = |sql: &Vec<(char, String)>| {
                sql.windows(3)
                    .any(|t| t[0].1 == "main" && t[1].0 == '.' && t[2].1 == *name)
            };
            if above.clone().any(qualified) || !above.any(|sql| names_part(sql, name)) {
                texts.push(text.clone());
                views.insert(view.clone());
                reads.tables.insert(name.clone());
            }
        }
        if let Some(date) = DATES.iter().find(|date| reads.functions.contains(**date))
            && let Some(function) = texts.iter().find_map(|text| reads_clock(text, date))
        {
            return Err(call(function, VIEW_CLOCK));
        }
        let values = (steps.iter())
            .filter(|step| VALUE_STEPS.iter().any(|name| is(&step[1], name)))
            .count();
        let part = VIEW_VALUES_BYTES / i64::try_from(values).unwrap_or(i64::MAX).max(1);
        let view = ReadView {
            name: name.to_owned(),
            source: source.to_owned(),
            reads,
            longest: part.min(patched("_sqlite.MAX_FILE_BYTES", MAX_FILE_BYTES)),
            columns: vec![],
            compared: None,
        };
        Ok((view, chooses, views, tables))
    }
    /// py: line 524: the file's encoding, then each source in turn, and the keys that the
    /// statement relies on last.
    fn _check(&self, session: &pietto_drivers::sqlite::Session<'_>) -> Result<(), Box<Raised>> {
        use pietto_drivers::Value as Sql;
        let encoding = session
            .fetchall("PRAGMA encoding", &[])
            .map_err(sqlite_raised)?;
        if encoding != [vec![Sql::Str(PyStr::from("UTF-8"))]] {
            return Err(execution_error("SQLITE_FILE_ENCODING"));
        }
        for source in &self.facts.sources {
            self._check_source(session, source)?;
            if self.checks.is_none() {
                self._check_values(session, source)?;
                self._check_texts(session, source, true)?;
            }
        }
        if self.checks.is_some() {
            return Ok(()); // the data is what the rules are about
        }
        for source in &self.facts.sources {
            self._check_keys(session, source)?;
        }
        Ok(())
    }
    /// Only this verified statement owns its recursive relation. In particular,
    /// a check's count and sample do not lend it to other rules in the session.
    #[deny(clippy::panic, clippy::unwrap_used, clippy::expect_used)]
    fn execute_statement<T>(
        &self,
        session: &pietto_drivers::sqlite::Session<'_>,
        facts: &SQLiteExecutionFacts,
        arguments: &[pietto_drivers::Value],
        read: impl FnOnce(&mut pietto_drivers::sqlite::Cursor<'_>) -> T,
    ) -> Result<T, pietto_drivers::sqlite::SqliteError> {
        struct Active<'a>(&'a Shared);
        impl Drop for Active<'_> {
            fn drop(&mut self) {
                lock(self.0).recursive_relation = None;
            }
        }
        // The authorizer itself takes this lock during prepare and reprepare.
        let _active = facts.recursive_relation.map(|name| {
            lock(&self.state).recursive_relation = Some(name);
            Active(&self.state)
        });
        session.execute(&facts.sql, arguments, read)
    }

    /// The rules of `check()` in turn, in the attempt's one read transaction, which this ends.
    fn _checks(
        &self,
        session: &pietto_drivers::sqlite::Session<'_>,
        run: &Rules,
    ) -> Result<(), Box<Raised>> {
        lock(&self.state).checking = false;
        let (mut facts, mut bytes) = (Facts::new(), 0);
        run.run(
            &mut (),
            |(), _, statement, most| {
                self._checkpoint()?;
                self._check_facts(session, statement, &mut facts)?;
                let facts = &statement.facts;
                let rows = self
                    .execute_statement(session, facts, &[], |cursor| cursor.fetchmany(most))
                    .map_err(sqlite_raised)?
                    .map_err(|error| match (error.sqlite_errorcode, &facts.sources[..]) {
                        // A text that is no UTF-8, in a sample of a field that is no text.
                        (None, [source]) => {
                            let table = PremiseSubject::Relation;
                            self._fail("SQLITE_SOURCE_VALUES", &source.name, table, None)
                        }
                        _ => sqlite_raised(error),
                    })?;
                self._checkpoint()?;
                bytes += rows.iter().flatten().map(held).sum::<i64>();
                if bytes > self.limits.max_bytes {
                    return Err(execution_error("EXECUTION_RESOURCE_LIMIT"));
                }
                let cell = |value, kind: &str| {
                    let storage = kind.split_once('(').map_or(kind, |(storage, _)| storage);
                    let tag = match storage {
                        sqlite_result::DURATION => "Duration",
                        "sqlite_instant_text_us" | EPOCH => "Instant",
                        _ => _TAGS.get(storage).copied().unwrap_or_default(),
                    };
                    match tag {
                        "Decimal" => sqlite_result::stored_decimal(kind, &value).unwrap_or(value),
                        _ => sample(tag, value),
                    }
                };
                Ok((rows.into_iter())
                    .map(|row| {
                        (row.into_iter().zip(&facts.result))
                            .map(|(value, (_, kind, _))| cell(value, kind))
                            .collect()
                    })
                    .collect())
            },
            || Box::new(Raised::new(RESULT_ERROR, "SQLITE_RESULT_CHECK")),
            |(), rule, _, error| {
                // An error that ends the transaction ends its snapshot.
                let resumed = session.in_transaction() && self._checkpoint().is_ok();
                match rule_failure(&error, false, rule) {
                    Some(mut failure) if resumed => {
                        failure.premise = lock(&self.state).failed_premise.take().map(Arc::new);
                        Ok(failure)
                    }
                    _ => Err(error),
                }
            },
        )?;
        session
            .execute("COMMIT", &[], |_| ())
            .map_err(sqlite_raised)?;
        lock(&self.state).transaction = "COMMIT_ACK";
        Ok(())
    }
    /// The error `label` about the `subject` of `table`, which `count` rows or key values break.
    fn _fail(
        &self,
        label: &str,
        table: &str,
        subject: PremiseSubject,
        count: Option<i64>,
    ) -> Box<Raised> {
        lock(&self.state).failed_premise = Some(FailedPremise {
            count,
            ..FailedPremise::new("main", table, subject)
        });
        execution_error(label)
    }
    /// What the statement of a rule asks of its sources, each fact once: text that decodes, and for
    /// a query the values, the domains and the keys on which it relies. A fact that is known not to
    /// hold ends it before a scan.
    fn _check_facts(
        &self,
        session: &pietto_drivers::sqlite::Session<'_>,
        statement: &RuleStatement,
        facts: &mut Facts<Arc<SQLiteSourceField>>,
    ) -> Result<(), Box<Raised>> {
        let query = statement.query;
        let premise = |failed| std::mem::replace(&mut lock(&self.state).failed_premise, failed);
        let mut asked = Vec::new();
        for source in &statement.facts.sources {
            let fields = source.fields.iter().filter_map(|field| {
                let mut fact = (source.name.clone(), Asked::Values(field.clone()));
                // A value in its domain, whichever source declares it, decodes.
                let decodes = facts.iter().any(|((table, asked), held)| {
                    held.is_ok()
                        && *table == source.name
                        && matches!(asked, Asked::Values(known)
                            if (&known.column, &known.tag) == (&field.column, &field.tag))
                });
                if !(query || decodes) {
                    // Nothing of a field that no text gives, such as a Decimal kept as text, is
                    // decoded, which says nothing of a Text field over the same column.
                    if !decoded(field) {
                        return None;
                    }
                    fact.1 = Asked::Texts(field.column.clone());
                }
                Some((fact, field.clone()))
            });
            let keys = source.keys.iter().filter(|_| query).map(|key| {
                let columns = key.iter().map(|&at| source.fields[at].column.clone());
                (
                    (source.name.clone(), Asked::Key(columns.collect())),
                    key.clone(),
                )
            });
            asked.push((source, fields.collect::<Vec<_>>(), keys.collect::<Vec<_>>()));
        }
        for (_, fields, keys) in &asked {
            let fields = fields.iter().map(|(fact, _)| fact);
            for fact in fields.chain(keys.iter().map(|(fact, _)| fact)) {
                if facts.contains_key(fact) {
                    once(facts, fact.clone(), premise, || Ok(()))?;
                }
            }
        }
        for (source, fields, _) in &asked {
            let measure = |fields: Vec<Arc<SQLiteSourceField>>| {
                let part = SQLiteSourceTable {
                    name: source.name.clone(),
                    fields,
                    keys: Vec::new(),
                };
                if query {
                    self._check_values(session, &part)?;
                }
                self._check_texts(session, &part, query)
            };
            let mut fresh = fields.clone();
            fresh.retain(|(fact, _)| !facts.contains_key(fact));
            // One scan for all of them; only where it fails, one for each, which finds the field.
            if fresh.len() > 1 {
                match measure(fresh.iter().map(|(_, field)| field.clone()).collect()) {
                    Ok(()) => facts.extend(fresh.into_iter().map(|(fact, _)| (fact, Ok(())))),
                    Err(error) => {
                        self._checkpoint()?;
                        if !session.in_transaction() {
                            return Err(error);
                        }
                        lock(&self.state).failed_premise = None;
                    }
                }
            }
            for (fact, field) in fields {
                once(facts, fact.clone(), premise, || {
                    measure(vec![field.clone()])
                })?;
            }
        }
        for (source, _, keys) in &asked {
            for (fact, key) in keys {
                let part = SQLiteSourceTable {
                    keys: vec![key.clone()],
                    ..SQLiteSourceTable::clone(source)
                };
                once(facts, fact.clone(), premise, || {
                    self._check_keys(session, &part)
                })?;
            }
        }
        Ok(())
    }
    /// py: line 537: one scan per key, which counts the values that more than one row holds.
    fn _check_keys(
        &self,
        session: &pietto_drivers::sqlite::Session<'_>,
        source: &SQLiteSourceTable,
    ) -> Result<(), Box<Raised>> {
        use pietto_emit::_project::project_sqlite_sql::quoted;
        for key in &source.keys {
            self._checkpoint()?;
            let fields: Vec<&SQLiteSourceField> = key.iter().map(|&k| &*source.fields[k]).collect();
            let columns: Vec<String> = fields.iter().map(|f| quoted(&f.column)).collect();
            let tests: Vec<String> = columns
                .iter()
                .map(|c| format!("({c} IS NOT NULL)"))
                .collect();
            let keys: Vec<String> = (columns.iter().zip(&fields))
                .map(|(c, f)| {
                    format!(
                        "{c}{}",
                        if f.tag == "Text" {
                            " COLLATE BINARY"
                        } else {
                            ""
                        }
                    )
                })
                .collect();
            let sql = format!(
                "SELECT COUNT(*) FROM (SELECT 1 FROM `main`.{} WHERE {} GROUP BY {} \
                 HAVING (COUNT(*) > 1))",
                quoted(&source.name),
                tests.join(" AND "),
                keys.join(", ")
            );
            let repeated = session.fetchall(&sql, &[]).map_err(sqlite_raised)?;
            let count = (repeated.first())
                .and_then(|row| row.first())
                .and_then(whole);
            if count != Some(0) {
                let columns = fields.iter().map(|f| f.column.clone()).collect();
                let key = PremiseSubject::Key(columns);
                return Err(self._fail("SQLITE_SOURCE_UNIQUE", &source.name, key, count));
            }
        }
        Ok(())
    }
    /// py: line 560: Defences 4 and 5 and the row limit of 8.
    fn _check_source(
        &self,
        session: &pietto_drivers::sqlite::Session<'_>,
        source: &SQLiteSourceTable,
    ) -> Result<(), Box<Raised>> {
        use pietto_drivers::Value as Sql;
        use pietto_emit::_project::project_sqlite_sql::quoted;
        let fetch = |sql: &str, args: &[Sql]| session.fetchall(sql, args).map_err(sqlite_raised);
        let text = |v: &Sql, want: &str| matches!(v, Sql::Str(s) if s.as_str() == Some(want));
        let name = &source.name;
        let table = quoted(name);
        let refused = |label| self._fail(label, name, PremiseSubject::Relation, None);
        let listed = fetch(&format!("PRAGMA table_list({table})"), &[])?;
        if listed.is_empty() {
            return Err(refused("SQLITE_SOURCE_RELATION_MISSING"));
        }
        if listed.len() != 1
            || !(text(&listed[0][0], "main")
                && text(&listed[0][1], name)
                && text(&listed[0][2], "table"))
        {
            return Err(refused("SQLITE_SOURCE_OBJECT"));
        }
        // The integrity check computes an index's expression keys and WHERE clause and a
        // generated column's value: the file's own code, which the authorizer never sees.
        let indexes = fetch(&format!("PRAGMA index_list({table})"), &[])?;
        let names: Vec<String> = (indexes.iter())
            .map(|row| match &row[1] {
                Sql::Str(s) => s.as_str().unwrap_or_default().to_owned(),
                _ => String::new(),
            })
            .collect();
        lock(&self.state).indexes.extend(names.iter().cloned());
        if indexes
            .iter()
            .any(|row| whole(&row[4]).is_none_or(|v| v != 0))
        {
            return Err(refused("SQLITE_SOURCE_OBJECT"));
        }
        for index in &names {
            let keys = fetch(&format!("PRAGMA index_xinfo({})", quoted(index)), &[])?;
            if keys.iter().any(|key| whole(&key[1]) == Some(-2)) {
                return Err(refused("SQLITE_SOURCE_OBJECT"));
            }
        }
        // The columns of the table that holds a view's rows have no types; the view's had.
        if !lock(&self.state).views.contains(name) {
            self._check_columns(session, source, false)?;
        }
        let integrity = fetch(&format!("PRAGMA integrity_check({table})"), &[])?;
        if integrity != [vec![Sql::Str(PyStr::from("ok"))]] {
            return Err(refused("SQLITE_SOURCE_INTEGRITY"));
        }
        self._checkpoint()?;
        let source = format!("`main`.{table}");
        let count = fetch(&format!("SELECT count(*) FROM {source}"), &[])?;
        if count
            .first()
            .and_then(|row| row.first())
            .and_then(whole)
            .unwrap_or(0)
            > patched("_sqlite.MAX_SOURCE_ROWS", MAX_SOURCE_ROWS)
        {
            return Err(refused("SQLITE_SOURCE_LIMIT"));
        }
        Ok(())
    }
    /// The columns of a table, or of a `view`, against the fields that a statement reads.
    fn _check_columns(
        &self,
        session: &pietto_drivers::sqlite::Session<'_>,
        source: &SQLiteSourceTable,
        view: bool,
    ) -> Result<(), Box<Raised>> {
        use pietto_drivers::Value as Sql;
        use pietto_emit::_project::project_sqlite_sql::quoted;
        let text = |v: &Sql, want: &str| matches!(v, Sql::Str(s) if s.as_str() == Some(want));
        let name = &source.name;
        let of_column = |label, column: &str| {
            self._fail(label, name, PremiseSubject::Field(column.to_owned()), None)
        };
        let sql = format!("PRAGMA table_xinfo({})", quoted(name));
        let columns = session.fetchall(&sql, &[]).map_err(sqlite_raised)?;
        if let Some(row) = columns.iter().find(|row| whole(&row[6]) != Some(0)) {
            return Err(match &row[1] {
                Sql::Str(column) => {
                    of_column("SQLITE_SOURCE_COLUMNS", column.as_str().unwrap_or_default())
                }
                _ => {
                    let table = PremiseSubject::Relation;
                    self._fail("SQLITE_SOURCE_COLUMNS", name, table, None)
                }
            });
        }
        for field in &source.fields {
            // `{row[1]: row[2] for row in columns}`: the last row of a name wins.
            let kind = (columns.iter().rev())
                .find(|row| text(&row[1], &field.column))
                .map(|row| &row[2]);
            let kind = match kind {
                None => return Err(of_column("SQLITE_SOURCE_COLUMN_MISSING", &field.column)),
                Some(Sql::Str(kind)) => kind.as_str().unwrap_or("another type"),
                Some(_) => "another type",
            };
            let declared = || kind.to_owned();
            let column = if view {
                view_column(kind)
            } else {
                ColumnType::Sqlite {
                    declared: declared(),
                }
            };
            let admitted = match field.decimal {
                Some((storage, _)) => keeps_decimal(&column, storage),
                None => (storages(&column).iter()).any(|(_, tag)| tag.text() == field.tag),
            };
            if !admitted {
                let error = of_column("SQLITE_SOURCE_COLUMN_TYPE", &field.column);
                if let Some(premise) = &mut lock(&self.state).failed_premise {
                    premise.types = Some((declared(), Some(class(field).to_uppercase())));
                }
                return Err(error);
            }
        }
        Ok(())
    }
    /// The value check of Q6b (i): each value has the storage class and the domain that the
    /// contract gives its field.
    fn _check_values(
        &self,
        session: &pietto_drivers::sqlite::Session<'_>,
        source: &SQLiteSourceTable,
    ) -> Result<(), Box<Raised>> {
        use pietto_drivers::Value as Sql;
        use pietto_emit::_project::project_sqlite_sql::quoted;
        let (name, fields) = (&source.name, &source.fields);
        let source = format!("`main`.{}", quoted(name));
        let (mut tests, mut nulls, mut arguments) = (vec![], vec!["0".to_owned()], vec![]);
        for field in fields {
            let column = quoted(&field.column);
            let mut test = format!("typeof({column}) = '{}'", class(field));
            test += &match field.tag.as_str() {
                // Also a decimal text that is not canonical, or a REAL that no decimal rounds to.
                "Decimal" => {
                    let ((storage, scale), units) = (field.decimal.zip(field.bounds))
                        .ok_or_else(|| execution_error("SQLITE_SOURCE_VALUES"))?;
                    let outside = storage.outside(&column, scale, units).join(" OR ");
                    format!(" AND NOT ({outside})")
                }
                "Int" => {
                    if let Some((low, high)) = field.bounds {
                        arguments.push(Sql::Int(pyvalue::PyInt::from(low)));
                        arguments.push(Sql::Int(pyvalue::PyInt::from(high)));
                    }
                    format!(" AND {column} BETWEEN ? AND ?")
                }
                "Bool" => format!(" AND {column} IN (0, 1)"),
                "Float" => {
                    arguments.push(Sql::Float(f64::MAX));
                    format!(" AND abs({column}) <= ?")
                }
                "UUID" => format!(" AND length({column}) = 16"),
                _ => String::new(),
            };
            if field.nullable {
                test = format!("typeof({column}) = 'null' OR ({test})");
            } else {
                nulls.push(format!("{column} IS NULL"));
            }
            tests.push(format!("({test})"));
        }
        // A row whose test is false, or NULL, breaks a domain; the first one tells whether a
        // field declared non-null is NULL there.
        let all = if tests.is_empty() {
            "1".to_owned()
        } else {
            tests.join(" AND ")
        };
        let broken = session
            .fetchall(
                &format!(
                    "SELECT {} FROM {source} WHERE ({all}) IS NOT 1 LIMIT 1",
                    nulls.join(" OR ")
                ),
                &arguments,
            )
            .map_err(sqlite_raised)?;
        let Some(row) = broken.first() else {
            return Ok(());
        };
        // Which field it is: the first with such a row.
        let null = row.first().and_then(whole) == Some(1);
        let counts: Vec<String> = (fields.iter().zip(&tests))
            .map(|(field, test)| {
                let column = quoted(&field.column);
                let broken = if !null {
                    format!("{column} IS NOT NULL AND {test} IS NOT 1")
                } else if field.nullable {
                    "0".to_owned()
                } else {
                    format!("{column} IS NULL")
                };
                format!("COUNT(CASE WHEN {broken} THEN 1 END)")
            })
            .collect();
        let counts = session
            .fetchall(
                &format!("SELECT {} FROM {source}", counts.join(", ")),
                if null { &[] } else { &arguments },
            )
            .map_err(sqlite_raised)?;
        let label = if null {
            "SQLITE_SOURCE_NULL"
        } else {
            "SQLITE_SOURCE_VALUES"
        };
        let mut counted = fields.iter().zip(counts.iter().flatten());
        let Some((field, count)) = counted.find(|(_, count)| whole(count) != Some(0)) else {
            return Err(execution_error(label));
        };
        // A class that some of these values have and the field does not read.
        let (own, found) = (class(field), format!("typeof({})", quoted(&field.column)));
        let sql =
            format!("SELECT MIN({found}) FROM {source} WHERE {found} NOT IN ('null', '{own}')");
        let other = session.fetchall(&sql, &[]).map_err(sqlite_raised)?;
        let subject = PremiseSubject::Field(field.column.clone());
        let error = self._fail(label, name, subject, whole(count));
        if let (false, Some(Sql::Str(other))) = (null, other.first().and_then(|row| row.first()))
            && let Some(premise) = &mut lock(&self.state).failed_premise
        {
            let other = other.as_str().unwrap_or_default().to_owned();
            premise.types = Some((other, Some(own.to_owned())));
        }
        Err(error)
    }
    /// The texts of the Text, Date and Timestamp fields decode, and where a statement `relies` on
    /// their domains each lies in its own.
    fn _check_texts(
        &self,
        session: &pietto_drivers::sqlite::Session<'_>,
        source: &SQLiteSourceTable,
        relies: bool,
    ) -> Result<(), Box<Raised>> {
        use pietto_drivers::Value as Sql;
        use pietto_emit::_project::project_sqlite_sql::quoted;
        let (name, fields) = (&source.name, &source.fields);
        let source = format!("`main`.{}", quoted(name));
        let texts: Vec<&SQLiteSourceField> =
            fields.iter().map(|f| &**f).filter(|f| decoded(f)).collect();
        if texts.is_empty() {
            return Ok(());
        }
        // No SQL form finds invalid UTF-8, so each Text value is decoded here.
        let sql = format!(
            "SELECT {} FROM {source}",
            texts
                .iter()
                .map(|f| {
                    let column = quoted(&f.column);
                    let bytes = format!("CAST({column} AS BLOB)");
                    // The rules themselves count a value of another type, such as a BLOB.
                    match relies {
                        true => bytes,
                        false => format!("CASE WHEN typeof({column}) = 'text' THEN {bytes} END"),
                    }
                })
                .collect::<Vec<_>>()
                .join(", ")
        );
        // The first field found with such a value, and how many rows hold one in it.
        let mut broken: Option<(&SQLiteSourceField, i64)> = None;
        session
            .execute(&sql, &[], |cursor| -> Result<(), Box<Raised>> {
                loop {
                    let rows = cursor
                        .fetchmany(
                            usize::try_from(patched("_sqlite.FETCH_ROWS", FETCH_ROWS))
                                .unwrap_or(4096),
                        )
                        .map_err(sqlite_raised)?;
                    if rows.is_empty() {
                        return Ok(());
                    }
                    self._checkpoint()?;
                    for row in &rows {
                        for (field, raw) in texts.iter().zip(row) {
                            let holds = match raw {
                                Sql::None => true,
                                Sql::Bytes(raw) if !relies => std::str::from_utf8(raw).is_ok(),
                                Sql::Bytes(raw) if field.tag == "Text" => {
                                    _text_holds(raw, field.max_characters)
                                }
                                Sql::Bytes(raw) => std::str::from_utf8(raw)
                                    .ok()
                                    .and_then(|s| sqlite_result::civil(&field.tag, s))
                                    .is_some(),
                                _ => false,
                            };
                            if !holds {
                                let (first, count) = broken.get_or_insert((*field, 0));
                                *count += i64::from(std::ptr::eq(*first, *field));
                            }
                        }
                    }
                }
            })
            .map_err(sqlite_raised)??;
        broken.map_or(Ok(()), |(field, count)| {
            let field = PremiseSubject::Field(field.column.clone());
            Err(self._fail("SQLITE_SOURCE_VALUES", name, field, Some(count)))
        })
    }
    /// py: line 648: the compiled statement once, read to its end as checked rows; a `joined`
    /// one's in batches as delivery cuts and measures them, up to the first that crosses the
    /// limits, which delivery refuses.
    fn _query(&self, session: &pietto_drivers::sqlite::Session<'_>) -> Result<Read, Box<Raised>> {
        lock(&self.state).checking = false;
        let (result, limits) = (&self.facts.result, &self.limits);
        let arguments = (self._arguments.iter())
            .map(argument)
            .collect::<Result<Vec<_>, _>>()?;
        let read = self
            .execute_statement(session, &self.facts, &arguments, |cursor| {
                let labels = cursor.description().unwrap_or_default();
                if !labels.iter().eq(result.iter().map(|(label, _, _)| label)) {
                    return Err(Box::new(Raised::new(RESULT_ERROR, "SQLITE_RESULT_CHECK")));
                }
                if !self.facts.joined {
                    let mut rows = vec![];
                    loop {
                        let chunk = cursor
                            .fetchmany(patched("_sqlite.FETCH_ROWS", FETCH_ROWS) as usize)
                            .map_err(sqlite_raised)?;
                        if chunk.is_empty() {
                            return Ok(Read::Rows(rows));
                        }
                        self._checkpoint()?;
                        rows.extend(chunk);
                    }
                }
                let mut table = Table {
                    schema: result_schema(result)?,
                    batches: vec![],
                };
                let (mut merged, mut count, mut size) = (0, 0_i64, 0_i64);
                // `verify_execution_limits` admits only a positive `batch_rows`.
                let fetch = usize::try_from(limits.batch_rows).unwrap_or(usize::MAX);
                loop {
                    let chunk = cursor.fetchmany(fetch).map_err(sqlite_raised)?;
                    if chunk.is_empty() {
                        break;
                    }
                    self._checkpoint()?;
                    let batch = bind_result(&chunk, result)?;
                    let nbytes = duckdb_result::nbytes(&batch) as i64;
                    count += batch.num_rows() as i64;
                    size += nbytes;
                    table.batches.push(batch);
                    if nbytes > limits.batch_bytes
                        || count > limits.max_rows
                        || size > limits.max_bytes
                    {
                        break;
                    }
                    // Beside its values a chunk takes about half a kilobyte a column, most of its
                    // memory where `batch_rows` is small: 32 of them become one.
                    if table.batches.len() == merged + 32 {
                        table.merge(merged)?;
                        merged += 1;
                    }
                }
                Ok(Read::Table(table))
            })
            .map_err(sqlite_raised)??;
        session
            .execute("COMMIT", &[], |_| ())
            .map_err(sqlite_raised)?;
        lock(&self.state).transaction = "COMMIT_ACK";
        Ok(read)
    }
    /// py: line 684: the session and the checks, the statement, disconnect, then the result.
    ///
    /// # Errors
    /// `EXECUTION_REUSE` (the attempt untouched), or what failed, after `_failed`.
    pub fn open(&self) -> Result<(), Box<Raised>> {
        {
            let mut s = lock(&self.state);
            if s.started.is_some() || s.closed {
                return Err(execution_error("EXECUTION_REUSE"));
            }
            s.started = Some(std::time::Instant::now());
        }
        let mut phase = "driver";
        let result = (|| -> Result<(), Box<Raised>> {
            self._checkpoint()?;
            pinned().map_err(|error| Box::new(Raised::from(&error)))?;
            phase = "file";
            let (path, held) = _file(&self._path)
                .and_then(|path| {
                    // Lead ruling R-W9-39: not while another SQLite copy of this process may hold it.
                    let held = pietto_drivers::in_process::admit(&path)
                        .map_err(|_| ExecutionError::new("SQLITE_FILE_IN_PROCESS"))?;
                    Ok((path, held))
                })
                .map_err(|e| Box::new(Raised::from(&PlanRaised::from(e))))?;
            phase = "session";
            self._session(&path, held)?;
            phase = "source";
            self._views()?;
            let read = {
                let slot = self
                    ._connection
                    .lock()
                    .unwrap_or_else(std::sync::PoisonError::into_inner);
                let connection = slot
                    .as_ref()
                    .ok_or_else(|| execution_error("EXECUTION_CANCELED"))?;
                let session = connection.session().map_err(sqlite_raised)?;
                self._check(&session)?;
                phase = "query";
                match &self.checks {
                    None => Some(self._query(&session)?),
                    Some(run) => {
                        self._checks(&session, run)?;
                        None
                    }
                }
            };
            phase = "finalization";
            self._disconnect();
            if !lock(&self.state).cleanup_errors.is_empty() {
                return Err(execution_error("EXECUTION_FINALIZATION"));
            }
            self._checkpoint()?;
            let Some(read) = read else {
                return self._complete(&mut phase);
            };
            phase = "result";
            let table = match read {
                Read::Table(table) => table,
                Read::Rows(rows) => {
                    let batch = bind_result(&rows, &self.facts.result)?;
                    Table {
                        schema: batch.schema(),
                        batches: vec![batch],
                    }
                }
            };
            *self.batches() = Some(DuckDBBatches::new(Some(table), self.limits.clone()));
            lock(&self.state).delivery = "OPEN";
            Ok(())
        })();
        result.inspect_err(|error| {
            // The wait for a lock ends at the deadline, which caused its error.
            if error.sqlite_errorcode.is_some_and(|code| code & 0xFF == 5) && self._expired() {
                cancel_state(&self.state, true);
            }
            self._failed(error, phase);
        })
    }
    /// py: line 727
    pub fn __enter__(&self) -> Result<(), Box<Raised>> {
        self.open()
    }
    /// py: line 730
    #[must_use]
    pub fn __iter__(&self) -> &Self {
        self
    }
    /// py: line 733: the next batch of the checked result, or `None` where Python raises
    /// `StopIteration`.
    ///
    /// # Errors
    /// What failed, after `_failed`.
    pub fn __next__(&self) -> Result<Option<Arc<DuckDBBatch>>, Box<Raised>> {
        if lock(&self.state).closed {
            return Ok(None);
        }
        if lock(&self.state).started.is_none() {
            self.open()?;
        }
        let mut phase = "delivery";
        let result = (|| -> Result<_, Box<Raised>> {
            self._checkpoint()?;
            let batch = {
                let mut batches = self.batches();
                let batches = batches.as_mut().ok_or_else(|| {
                    Box::new(Raised::new(
                        ("builtins", "AttributeError"),
                        "'NoneType' object has no attribute 'next'",
                    ))
                })?;
                batches.next()?
            };
            if let Some(batch) = batch {
                return Ok(Some(Arc::new(batch)));
            }
            self._complete(&mut phase)?;
            Ok(None)
        })();
        result.inspect_err(|error| self._failed(error, phase))
    }
    /// The end of an attempt whose result was read to its end.
    fn _complete(&self, phase: &mut &'static str) -> Result<(), Box<Raised>> {
        if !self._claim_terminal("COMPLETE") {
            return Err(execution_error("EXECUTION_CANCELED"));
        }
        {
            let mut s = lock(&self.state);
            s.source = "EOF";
            s.delivery = "COMPLETE";
        }
        *phase = "finalization";
        self._finish();
        let s = lock(&self.state);
        if s.primary.is_some() || !s.cleanup_errors.is_empty() {
            return Err(execution_error("EXECUTION_FINALIZATION"));
        }
        Ok(())
    }
    /// py: line 755
    pub fn _failed(&self, error: &Raised, phase: &str) {
        self._claim_terminal("FAILED");
        {
            let mut s = lock(&self.state);
            if s.primary.is_none() {
                s.primary = Some(execution_failure(phase, &error.name));
            }
            if s.cancel_requested && error.sqlite_errorcode == Some(9) {
                s.cancel_observed = true;
            }
            if s.source != "EOF" {
                s.source = "INCOMPLETE";
            }
            s.delivery = "FAILED";
        }
        self._finish();
    }
    /// py: line 769
    pub fn cancel(&self, deadline: bool) -> CancelReply {
        cancel_state(&self.state, deadline)
    }
    /// py: line 793: roll back a read transaction still open, then close; each failed step is a
    /// cleanup failure.
    pub fn _disconnect(&self) {
        // shortcut: Python's check_same_thread makes a close from another thread a cleanup
        // failure; here it waits for the consumer's statement. Upgrade with the handle's threads.
        let connection = {
            let mut slot = self
                ._connection
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            lock(&self.state).interrupt = None;
            slot.take()
        };
        let Some(mut connection) = connection else {
            return;
        };
        // A cancelled or expired attempt's handler would stop ROLLBACK too.
        let rolled = connection.set_progress_handler(None, 0).and_then(|()| {
            if connection.in_transaction()? {
                connection.session()?.execute("ROLLBACK", &[], |_| ())?;
                lock(&self.state).transaction = "ROLLBACK_ACK";
            }
            Ok(())
        });
        if let Err(error) = rolled {
            let failure = execution_failure("transaction", &sqlite_raised(error).name);
            lock(&self.state).cleanup_errors.push(failure);
        }
        if let Err(error) = connection.close() {
            let failure = execution_failure("close", &sqlite_raised(error).name);
            lock(&self.state).cleanup_errors.push(failure);
        }
    }
    /// py: line 816
    pub fn _finish(&self) {
        {
            let mut s = lock(&self.state);
            if s.closed || s.finalizing {
                return;
            }
            s.finalizing = true;
        }
        self._disconnect();
        let mut s = lock(&self.state);
        s.closed = true;
        s.finalizing = false;
        s.cleanup = if s.cleanup_errors.is_empty() {
            "CLOSED"
        } else {
            "FAILED"
        };
    }
    /// py: line 827
    pub fn close(&self) {
        if lock(&self.state).closed {
            return;
        }
        let won = self._claim_terminal("STOPPED_EARLY");
        if !won && lock(&self.state).terminal != Some("STOPPED_EARLY") {
            self._finish();
            return;
        }
        {
            let mut s = lock(&self.state);
            if s.source != "EOF" {
                s.source = "EARLY_CLOSE";
            }
            if !matches!(s.delivery, "FAILED" | "COMPLETE") {
                s.delivery = "INCOMPLETE";
            }
        }
        self._finish();
    }
    /// py: line 839: `error` is the class name of the consumer's exception, if any.
    pub fn __exit__(&self, error: Option<&str>) -> bool {
        if let Some(kind) = error {
            let mut s = lock(&self.state);
            if s.primary.is_none() {
                s.primary = Some(execution_failure("consumer", kind));
                s.delivery = "FAILED";
            }
        }
        self.close();
        false
    }
    /// py: line 855
    pub fn outcome(&self) -> ExecutionOutcome {
        let s = lock(&self.state);
        let batches = self.batches();
        let counted = |count: fn(&DuckDBBatches) -> i64| batches.as_ref().map_or(0, count);
        ExecutionOutcome {
            attempt: self.attempt.clone(),
            source: s.source.to_owned(),
            transaction: s.transaction.to_owned(),
            delivery: s.delivery.to_owned(),
            cleanup: s.cleanup.to_owned(),
            rows: counted(|b| b.rows),
            batches: counted(|b| b.batches),
            bytes: counted(|b| b.bytes),
            primary: s.primary.clone(),
            cleanup_failures: s.cleanup_errors.clone(),
            cancel_requested: s.cancel_requested,
            cancel_sent: s.cancel_sent,
            cancel_observed: s.cancel_observed,
            notes: Vec::new(),
        }
    }
}

/// What `_query` read: the rows of a statement, or the checked batches of a `joined` one.
enum Read {
    Rows(Vec<Vec<pietto_drivers::Value>>),
    Table(Table),
}

/// The bytes that a value of a sample holds.
fn held(value: &pietto_drivers::Value) -> i64 {
    use pietto_drivers::Value as Sql;
    let bytes = match value {
        Sql::Str(text) => text.len(),
        Sql::Bytes(bytes) => bytes.len(),
        _ => 8,
    };
    i64::try_from(bytes).unwrap_or(i64::MAX)
}

/// Bind UUIDs in network byte order and civil values as canonical text.
fn argument(value: &PyValue) -> Result<pietto_drivers::Value, Box<Raised>> {
    use pietto_drivers::Value as Sql;
    Ok(match value {
        PyValue::None => Sql::None,
        PyValue::Bool(flag) => Sql::Bool(*flag),
        PyValue::Int(int) => Sql::Int(int.clone()),
        PyValue::Float(float) => Sql::Float(*float),
        PyValue::Str(text) => Sql::Str(text.clone()),
        PyValue::Uuid(value) => Sql::Bytes(value.to_be_bytes().to_vec()),
        PyValue::Date(d) => Sql::Str(PyStr::from(d.isoformat().as_str())),
        PyValue::Datetime(d) if d.utcoffset.is_none() => {
            Sql::Str(PyStr::from(d.isoformat_micro().as_str()))
        }
        _ => {
            return Err(Box::new(Raised::new(
                ("builtins", "TypeError"),
                "not a sqlite_file argument",
            )));
        }
    })
}

/// exec's `project_sqlite_result.result_schema`, raised as this crate's errors.
fn result_schema(columns: &[(String, String, bool)]) -> Result<SchemaRef, Box<Raised>> {
    sqlite_result::result_schema(columns).map_err(|error| Box::new(Raised::from(&error)))
}

/// exec's `project_sqlite_result.bind_result`, raised as this crate's errors.
fn bind_result(
    rows: &[Vec<pietto_drivers::Value>],
    columns: &[(String, String, bool)],
) -> Result<RecordBatch, Box<Raised>> {
    // Test seam: a spy that Python's tests wrap around `results.bind_result` (its row count).
    #[cfg(feature = "forge-hooks")]
    if let Some(spy) = pietto_emit::_project::forge_hooks::hook::<fn(usize)>("results.bind_result")
    {
        spy(rows.len());
    }
    sqlite_result::bind_result(rows, columns).map_err(|error| Box::new(Raised::from(&error)))
}

/// What `typeof` says of a value of `field`; in capitals, a type that its column can have.
fn class(field: &SQLiteSourceField) -> &'static str {
    match (field.decimal, field.tag.as_str()) {
        (Some((storage, _)), _) => storage.class(),
        (None, "Int" | "Bool") => "integer",
        (None, "Float") => "real",
        (None, "Bytes" | "UUID") => "blob",
        _ => "text",
    }
}

/// Whether a value of `field` is a text that the route decodes.
fn decoded(field: &SQLiteSourceField) -> bool {
    matches!(field.tag.as_str(), "Text" | "Date" | "Timestamp")
}

/// py: `execution/_sqlite.py:874`
/// A `Text` value's bytes (the column `CAST` to `BLOB`; never `NULL` here): strict UTF-8 without
/// NUL, of at most `longest` characters (`None`: the field's `max_characters` is no `int`).
pub fn _text_holds(raw: &[u8], longest: Option<i64>) -> bool {
    if raw.contains(&0) {
        return false;
    }
    let Ok(text) = std::str::from_utf8(raw) else {
        return false;
    };
    longest.is_some_and(|longest| i64::try_from(text.chars().count()).is_ok_and(|n| n <= longest))
}
