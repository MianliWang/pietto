//! `project_refinement_rendering.render` against the oracle: one fixed closed statement (plus the
//! original values of each artifact's last unit) rendered over every VERIFIED PostgreSQL/MySQL
//! emission of every owner of pietto-emit's `verification_mutants.jsonl` projects and of
//! `render_projects.jsonl` (`tools/exec1/render_projects.py`: original parameter uses, `now()`),
//! plain, with a statement clock and in seven refusals (0.2.3 had an eighth, of a misspelled order
//! direction, which `KeyOrder` cannot hold), and `_Bytes(...).run()` (refinement
//! verification's byte recognizer) over each rendered native statement and six mutants of it;
//! the oracle facts are
//! `tools/exec1/dump_render.py` (191f0eed). SQL text, uses (domain, index, owner, value repr) and arguments, or the error.
//! The MySQL statements of eight input projects that read a relation that MySQL stores twice, which
//! round 4 of lane marker refused, are dropped from the fixtures by hand; five of them now read a
//! copy of the relation for each read, which these oracle facts do not hold.
//! The fixtures' MySQL texts carry the statement's optimizer hint, added by hand; a statement
//! without it, or with another, is refused beside those facts.

use std::path::PathBuf;
use std::sync::Arc;

use pietto_emit::_project::project_sql_emission_ast::RowColumn;
use pietto_emit::_project::project_sql_emission_ast::Unit;
use pietto_emit::_project::project_sql_emission_cli::{_emit_owner, _prepare_emission_context};
use pietto_emit::_project::project_sql_emission_inspection::{
    InspectionArtifact, InspectionColumn, InspectionRequest, inspect_project_sql_emission,
};
use pietto_emit::_project::project_sql_emission_rendering::{MysqlNeeds, mysql_hint};
use pietto_emit::py::EmissionOutcomeOrDuckDBEmissionOrSQLiteEmission as Outcome;
use pietto_emit::py::SQLSelectOrSQLRowQueryOrSQLJoinQuery as Ast;
use pietto_exec::_project::project_execution_binding_verification::UseOwner;
use pietto_exec::_project::project_refinement::{existence_reads, refuse_block_reads};
use pietto_exec::_project::project_refinement_order::KeyOrder;
use pietto_exec::_project::project_refinement_rendering::{
    Arg, CTE, Expr, Join, NativeStatement, Order, ParameterUse, Relation, Select, SetQuery, Source,
    Statement, UseOwnerValue, conjunction, integer, null_equal, r#ref, render,
};
use pietto_exec::_project::project_refinement_verification::_Bytes;
use pietto_exec::py::ArtifactFields;
use pietto_exec::py::SelectOrSetQuery as Q;
use pietto_exec::py::{EmissionArtifactOrCompiledEmissionArtifact as Artifact, IntOrExpr};
use pietto_plan::_project::project_sql_emission_parameters::{Parameter, PyValue, Slot};
use pietto_plan::_project::project_sql_plan_literals::ProjectSQLLiteralPolicy;
use pyvalue::PyStr;
use pyvalue::json::{Key, Value};
use pyvalue::json_read::{Hooks, loads};

fn get<'a>(value: &'a Value, name: &str) -> &'a Value {
    let Value::Object(pairs) = value else {
        panic!("not an object")
    };
    &pairs
        .iter()
        .find(|(key, _)| *key == Key::Str(PyStr::from(name)))
        .expect(name)
        .1
}

fn s(value: &Value) -> String {
    let Value::Str(text) = value else {
        panic!("not a string: {value:?}")
    };
    text.as_str().expect("UTF-8").to_owned()
}

fn int(value: &Value) -> i64 {
    let Value::Int(value) = value else {
        panic!("not an int")
    };
    value.decimal_unlimited().parse().expect("int")
}

fn items(value: &Value) -> &[Value] {
    let Value::Array(items) = value else {
        panic!("not an array")
    };
    items
}

const CLOCK: &str = "2000-01-01 00:00:00.000000";

fn pages() -> Vec<PyValue> {
    vec![
        PyValue::Int(pyvalue::PyInt::from(7)),
        PyValue::Bool(true),
        PyValue::Str(PyStr::from("x\u{e9}")),
        PyValue::Decimal(
            pietto_plan::_project::project_sql_emission_parameters::DecimalValue::Finite(
                pyvalue::decimal::PyDecimal::from_literal("1.50").expect("decimal"),
            ),
        ),
        PyValue::None,
    ]
}

fn e(kind: &str, args: Vec<Arg>) -> Arc<Expr> {
    Expr::new(kind, args)
}

fn x(value: &Arc<Expr>) -> Arg {
    Arg::Expr(value.clone())
}

fn page(
    index: i64,
    tag: &str,
    precision: Option<i64>,
    scale: Option<i64>,
    kind: &str,
) -> Arc<Expr> {
    let bound = |v: Option<i64>| v.map_or(Arg::None, Arg::Int);
    e(
        kind,
        vec![
            Arg::Int(index),
            Arg::Str(tag.to_owned()),
            bound(precision),
            bound(scale),
        ],
    )
}

fn relation(name: &[&str], alias: &str) -> Option<Source> {
    Some(Source::Relation(Arc::new(Relation {
        name: name.iter().map(|n| (*n).to_owned()).collect(),
        alias: alias.to_owned(),
    })))
}

fn select(columns: Vec<(&str, Arc<Expr>)>, source: Option<Source>) -> Select {
    Select::new(
        columns
            .into_iter()
            .map(|(n, v)| (n.to_owned(), v))
            .collect(),
        source,
    )
}

/// The last unit's original values, as refinement syntax over alias `t` (`originals`).
fn originals(
    artifact: &Arc<dyn pietto_emit::_project::project_sql_emission::EmissionArtifact>,
) -> Vec<(String, Arc<Expr>)> {
    let request = artifact.base().expect("exact").request.clone();
    let view = inspect_project_sql_emission(
        &InspectionArtifact::Project(artifact.clone()),
        &InspectionRequest::Project(request),
        &pietto_compiled::ports::CompiledEmissionCheckImpl,
    )
    .expect("inspection");
    let t = || Arg::Str("t".to_owned());
    let mut found = Vec::new();
    for (i, column) in view.columns.iter().enumerate() {
        let value = match column {
            InspectionColumn::Row(RowColumn::Value(c)) => {
                e("original_scalar", vec![Arg::Value(c.value.clone()), t()])
            }
            InspectionColumn::Row(RowColumn::AggregateValue(c)) => e(
                "original_aggregate",
                vec![Arg::Aggregate(c.clone()), t(), Arg::Bool(false)],
            ),
            InspectionColumn::Row(RowColumn::Window(c)) => e(
                "window",
                vec![
                    Arg::Window(c.clone()),
                    t(),
                    Arg::Exprs(if i % 2 == 1 {
                        vec![r#ref("t", "p")]
                    } else {
                        vec![]
                    }),
                    Arg::Orders(vec![Arc::new(Order {
                        value: r#ref("t", "o"),
                        order: descending(true),
                    })]),
                    Arg::Bool(i % 3 == 0),
                ],
            ),
            _ => continue,
        };
        found.push((format!("v{i}"), value));
    }
    found
}

/// PostgreSQL's and MySQL's plain orders: these keys are never None.
fn descending(descending: bool) -> KeyOrder {
    KeyOrder {
        descending,
        nulls_first: false,
        nullable: false,
    }
}

struct Options {
    join: &'static str,
    set_kind: &'static str,
    tag: &'static str,
    precision: i64,
    source: bool,
    offset: IntOrExpr,
    kind: &'static str,
}

impl Default for Options {
    fn default() -> Self {
        Self {
            join: "LEFT",
            set_kind: "UNION",
            tag: "Text",
            precision: 10,
            source: true,
            offset: IntOrExpr::Int(5),
            kind: "page",
        }
    }
}

/// `statement` of the dump script.
fn statement(values: &[(String, Arc<Expr>)], o: Options) -> Arc<Statement> {
    let (a, b) = (r#ref("t", "a"), r#ref("u", "b\"`"));
    let mut columns: Vec<(String, Arc<Expr>)> = values.to_vec();
    let mut k5 = select(
        vec![("x", page(0, "Int", None, None, "page"))],
        relation(&["w"], "z"),
    );
    k5.limit = Some(IntOrExpr::Int(1));
    let fixed: Vec<(&str, Arc<Expr>)> = vec![
        ("k0", integer(i64::MIN)),
        ("k1", e("null", vec![])),
        ("k2", e("and", vec![])),
        (
            "k3",
            e(
                "or",
                vec![
                    x(&e("=", vec![x(&a), x(&integer(1))])),
                    x(&e("is_null", vec![x(&b)])),
                ],
            ),
        ),
        (
            "k4",
            e(
                "case",
                vec![
                    x(&e("not", vec![x(&e("is_not_null", vec![x(&a)]))])),
                    x(&e(
                        "cast_integer",
                        vec![x(&e("+", vec![x(&a), x(&integer(2))]))],
                    )),
                    x(&e("-", vec![x(&integer(3)), x(&a)])),
                ],
            ),
        ),
        (
            "k5",
            e("scalar_query", vec![Arg::Query(Q::Select(Arc::new(k5)))]),
        ),
        (
            "k6",
            e(
                "exists",
                vec![Arg::Query(Q::SetQuery(Arc::new(SetQuery {
                    left: Q::Select(Arc::new(select(
                        vec![("y", integer(1))],
                        relation(&["w"], "z"),
                    ))),
                    right: Q::Select(Arc::new(select(
                        vec![("y", page(1, "Bool", None, None, "page"))],
                        relation(&["w"], "z"),
                    ))),
                    kind: "EXCEPT".to_owned(),
                    quantifier: "DISTINCT".to_owned(),
                })))],
            ),
        ),
        ("k7", page(2, o.tag, None, None, "page")),
        ("k8", page(3, "Decimal", Some(o.precision), Some(2), "page")),
        ("k9", page(4, "Int", None, None, "page")),
        ("k10", page(0, "Int", None, None, "page")),
        (
            "k11",
            if o.kind != "page" {
                e(o.kind, vec![x(&e("<", vec![x(&a), x(&b)]))])
            } else {
                page(1, "Bool", None, None, "page")
            },
        ),
    ];
    columns.extend(fixed.into_iter().map(|(n, v)| (n.to_owned(), v)));
    let source = o.source.then(|| {
        Source::Join(Arc::new(Join {
            left: relation(&["s'1", "tbl\"x"], "t").expect("relation"),
            right: relation(&["w"], "u").expect("relation"),
            kind: o.join.to_owned(),
            condition: Some(null_equal(&a, &b)),
        }))
    });
    let mut query = Select::new(columns, source);
    query.r#where = Some(conjunction([
        e("<>", vec![x(&a), x(&b)]),
        e(">=", vec![x(&a), x(&integer(0))]),
        e(">", vec![x(&a), x(&b)]),
    ]));
    query.groups = vec![a.clone(), b.clone()];
    query.orders = vec![
        Arc::new(Order {
            value: a.clone(),
            order: descending(false),
        }),
        Arc::new(Order {
            value: b.clone(),
            order: descending(true),
        }),
    ];
    query.limit = Some(IntOrExpr::Expr(page(0, "Int", None, None, "page_limit")));
    query.offset = o.offset;
    query.distinct = true;
    let mut second = select(
        vec![("a", integer(3)), ("b", integer(4))],
        relation(&["x"], "q"),
    );
    second.limit = Some(IntOrExpr::Int(2));
    let cte = CTE {
        name: "w".to_owned(),
        columns: vec!["a".to_owned(), "b".to_owned()],
        query: Q::SetQuery(Arc::new(SetQuery {
            left: Q::Select(Arc::new(select(
                vec![
                    ("a", integer(1)),
                    ("b", e("<=", vec![x(&a), x(&integer(2))])),
                ],
                relation(&["x"], "q"),
            ))),
            right: Q::Select(Arc::new(second)),
            kind: o.set_kind.to_owned(),
            quantifier: "ALL".to_owned(),
        })),
    };
    Arc::new(Statement {
        ctes: vec![Arc::new(cte)],
        query: Arc::new(query),
    })
}

/// Python `repr` of an argument value.
fn repr(value: &PyValue) -> String {
    match value {
        PyValue::None => "None".to_owned(),
        PyValue::Bool(b) => if *b { "True" } else { "False" }.to_owned(),
        PyValue::Int(i) => i.decimal_unlimited(),
        PyValue::Float(f) => pyvalue::float::repr(*f),
        PyValue::Str(text) => pyvalue::repr::repr_str(text),
        other => panic!("unexpected argument {other:?}"),
    }
}

#[derive(Debug, PartialEq)]
enum Found {
    Ok(
        String,
        Vec<(String, i64, String, String)>,
        Vec<String>,
        Vec<(String, String)>,
    ),
    Err(String),
}

fn expected(value: &Value) -> Found {
    if let Value::Object(pairs) = value
        && pairs
            .iter()
            .any(|(k, _)| *k == Key::Str(PyStr::from("error")))
    {
        return Found::Err(s(get(value, "error")));
    }
    Found::Ok(
        s(get(value, "sql")),
        items(get(value, "uses"))
            .iter()
            .map(|u| {
                let u = items(u);
                (s(&u[0]), int(&u[1]), s(&u[2]), s(&u[3]))
            })
            .collect(),
        items(get(value, "arguments")).iter().map(s).collect(),
        match get(value, "bytes") {
            Value::Object(pairs) => pairs
                .iter()
                .map(|(k, v)| {
                    let Key::Str(k) = k else { panic!("key") };
                    (k.as_str().expect("UTF-8").to_owned(), s(v))
                })
                .collect(),
            _ => panic!("bytes"),
        },
    )
}

/// `MUTANTS` of the dump script.
fn mutants(n: &NativeStatement) -> Vec<(&'static str, NativeStatement)> {
    let with =
        |sql: Vec<u8>, uses: Vec<Arc<ParameterUse>>, arguments: Vec<PyValue>| NativeStatement {
            statement: n.statement.clone(),
            sql,
            uses,
            arguments,
        };
    let mut flipped = n.sql.clone();
    let i = flipped.len() / 2;
    if i < flipped.len() && flipped[i] < 0x80 && flipped[i] != b'X' {
        flipped[i] = b'X';
    }
    let mut shifted = n.uses.clone();
    if let Some(u) = shifted.first().cloned() {
        shifted[0] = Arc::new(ParameterUse {
            domain: u.domain.clone(),
            owner: u.owner.clone(),
            index: u.index + 1,
            value: u.value.clone(),
            original: u.original.clone(),
        });
    }
    let mut reversed = n.arguments.clone();
    reversed.reverse();
    let mut extra = n.arguments.clone();
    extra.push(PyValue::None);
    let (sql, uses, arguments) = (&n.sql, &n.uses, &n.arguments);
    vec![
        ("native", with(sql.clone(), uses.clone(), arguments.clone())),
        (
            "drop_byte",
            with(
                sql[..sql.len().saturating_sub(1)].to_vec(),
                uses.clone(),
                arguments.clone(),
            ),
        ),
        ("flip", with(flipped, uses.clone(), arguments.clone())),
        (
            "drop_use",
            with(
                sql.clone(),
                uses[..uses.len().saturating_sub(1)].to_vec(),
                arguments.clone(),
            ),
        ),
        ("shift_use", with(sql.clone(), shifted, arguments.clone())),
        ("reverse", with(sql.clone(), uses.clone(), reversed)),
        ("extra", with(sql.clone(), uses.clone(), extra)),
    ]
}

/// The statement without its hint, with it changed or written twice, and with that of a statement
/// that differs in whether it holds an INTERSECT or EXCEPT.
fn unpinned(sql: &[u8]) -> Vec<Vec<u8>> {
    let sql = std::str::from_utf8(sql).expect("UTF-8");
    let sets = [" INTERSECT ", " EXCEPT "].iter().any(|s| sql.contains(s));
    let hint_of = |sets| {
        let needs = MysqlNeeds {
            windows: false,
            sets,
            ..MysqlNeeds::default()
        };
        format!("{} ", mysql_hint(needs.read_in(sql.as_bytes())))
    };
    let (hint, other) = (&hint_of(sets), &hint_of(!sets));
    assert_eq!(sql.matches(hint).count(), 1, "{sql}");
    [
        "",
        "/* a comment */ ",
        &hint.replace("firstmatch=on", "firstmatch=off"),
        &hint.replace("derived_merge=on,", ""),
        &hint.repeat(2),
        other,
    ]
    .iter()
    .map(|other| sql.replace(hint, other).into_bytes())
    .collect()
}

fn found(artifact: &Artifact, statement: &Arc<Statement>, clock: Option<&PyValue>) -> Found {
    let base = match artifact {
        Artifact::EmissionArtifact(a) => a.base().expect("exact"),
        _ => unreachable!(),
    };
    let plan = base.request.plan().expect("plan");
    let owner = |value: &UseOwnerValue| match value {
        UseOwnerValue::Index(i) => format!("index:{i}"),
        UseOwnerValue::Original(UseOwner::Slot(Slot::Project(slot))) => plan
            .literal_slots
            .iter()
            .position(|s| Arc::ptr_eq(s, slot))
            .map_or("other".to_owned(), |i| format!("slot:{i}")),
        UseOwnerValue::Original(UseOwner::Parameter(Parameter::Project(p))) => plan
            .parameters
            .iter()
            .position(|s| Arc::ptr_eq(s, p))
            .map_or("other".to_owned(), |i| format!("parameter:{i}")),
        _ => "other".to_owned(),
    };
    match render(statement, artifact, &pages(), None, clock) {
        Err(error) => Found::Err(format!("{}: {}", error.class, error.message)),
        Ok(native) => {
            let pages = pages();
            let mut verdicts: Vec<(String, String)> = mutants(&native)
                .into_iter()
                .map(|(name, mutant)| {
                    let verdict = _Bytes::new(&mutant, artifact, &pages, clock)
                        .and_then(|mut b| b.run())
                        .map_or_else(
                            |e| format!("{}: {}", e.class, e.message),
                            |()| "OK".to_owned(),
                        );
                    (name.to_owned(), verdict)
                })
                .collect();
            verdicts.sort();
            if artifact.fields().family() == "mysql" {
                let read = |native: &NativeStatement| {
                    _Bytes::new(native, artifact, &pages, clock).and_then(|mut b| b.run())
                };
                let unread = read(&native).err().map(|e| e.message);
                for sql in unpinned(&native.sql) {
                    let mutant = NativeStatement {
                        statement: native.statement.clone(),
                        sql,
                        uses: native.uses.clone(),
                        arguments: native.arguments.clone(),
                    };
                    let refusal = read(&mutant).expect_err("another hint");
                    // `_SQL`, or `_IDENTIFIER` where a second hint stands in a name's place; a
                    // statement that the reader cannot read is refused for that.
                    assert!(
                        refusal.message.starts_with("REFINEMENT_NATIVE_")
                            || unread.as_ref() == Some(&refusal.message),
                        "{}: {}",
                        refusal.message,
                        String::from_utf8_lossy(&mutant.sql)
                    );
                }
            }
            Found::Ok(
                String::from_utf8(native.sql.clone()).expect("UTF-8"),
                native
                    .uses
                    .iter()
                    .map(|u| (u.domain.clone(), u.index, owner(&u.owner), repr(&u.value)))
                    .collect(),
                native.arguments.iter().map(repr).collect(),
                verdicts,
            )
        }
    }
}

#[test]
fn render_matches_the_oracle() {
    let manifest = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    let projects: Vec<Value> = [
        "../pietto-emit/tests/fixtures/verification_mutants.jsonl",
        "tests/fixtures/render_projects.jsonl",
    ]
    .iter()
    .flat_map(|name| {
        std::fs::read_to_string(manifest.join(name))
            .expect("projects")
            .lines()
            .map(|line| loads(&PyStr::from(line), &mut Hooks::default()).expect("record"))
            .collect::<Vec<_>>()
    })
    .collect();
    let data =
        std::fs::read_to_string(manifest.join("tests/fixtures/render.jsonl")).expect("fixture");
    let base = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join("render");
    let _ = std::fs::remove_dir_all(&base);
    let clock = PyValue::Str(PyStr::from(CLOCK));
    let (mut cases, mut failures) = (0, Vec::new());
    for (number, line) in data.lines().enumerate() {
        let record = loads(&PyStr::from(line), &mut Hooks::default()).expect("record");
        let project = s(get(&record, "project"));
        let source = projects
            .iter()
            .find(|p| s(get(p, "project")) == project)
            .expect("project");
        let root = base.join(number.to_string());
        let Value::Object(files) = get(source, "files") else {
            panic!("files")
        };
        for (name, text) in files {
            let Key::Str(name) = name else { panic!("name") };
            let file = root.join(name.as_str().expect("UTF-8"));
            std::fs::create_dir_all(file.parent().expect("parent")).expect("dir");
            std::fs::write(&file, s(text)).expect("file");
        }
        let family = s(get(source, "family"));
        let policy = match s(get(source, "policy")).as_str() {
            "preserve" => ProjectSQLLiteralPolicy::PreserveLiterals,
            _ => ProjectSQLLiteralPolicy::BindSafeLiterals,
        };
        let Ok(context) = _prepare_emission_context(&root, &"contract.json".into()) else {
            panic!("{project}: no emission context")
        };
        for want in items(get(&record, "artifacts")) {
            let owner = usize::try_from(int(get(want, "owner"))).expect("owner");
            let Outcome::EmissionOutcome(outcome) =
                _emit_owner(&context, &context.owners[owner], &family, policy, false)
            else {
                panic!("{project} owner {owner}: not an emission outcome")
            };
            let artifact = outcome.artifact.clone().expect("artifact");
            let values = originals(&artifact);
            assert_eq!(
                values.len() as i64,
                int(get(want, "originals")),
                "{project} {owner}"
            );
            let artifact = Artifact::EmissionArtifact(artifact);
            // `project_refinement.refuse_block_reads` and each WHERE's `existence_reads` count.
            let ArtifactFields::Project(fields) = artifact.fields() else {
                unreachable!("a project artifact")
            };
            let units = match &fields.ast {
                Ast::SQLRowQuery(q) => q.bodies.clone(),
                Ast::SQLJoinQuery(q) => q.units.clone(),
                _ => Vec::new(),
            };
            let counts: Vec<i64> = (units.iter())
                .filter_map(|u| match u {
                    Unit::Row(body) => body.predicate.as_ref(),
                    _ => None,
                })
                .map(|p| existence_reads(&fields.arena, &p.value).len() as i64)
                .collect();
            let block_reads = get(want, "block_reads");
            assert_eq!(
                (counts, refuse_block_reads(&artifact).err().map(|e| e.0)),
                (
                    items(get(block_reads, "counts")).iter().map(int).collect(),
                    match get(block_reads, "verdict") {
                        Value::Null => None,
                        verdict => Some(s(verdict)),
                    }
                ),
                "{project} {owner}: block reads"
            );
            cases += 1;
            let options: Vec<(&str, Options, bool)> = vec![
                ("plain", Options::default(), false),
                ("clock", Options::default(), true),
                (
                    "join",
                    Options {
                        join: "OUTER",
                        ..Default::default()
                    },
                    false,
                ),
                (
                    "set",
                    Options {
                        set_kind: "MINUS",
                        ..Default::default()
                    },
                    false,
                ),
                (
                    "tag",
                    Options {
                        tag: "Float",
                        ..Default::default()
                    },
                    false,
                ),
                (
                    "precision",
                    Options {
                        precision: 66,
                        ..Default::default()
                    },
                    false,
                ),
                (
                    "source",
                    Options {
                        source: false,
                        ..Default::default()
                    },
                    false,
                ),
                (
                    "offset",
                    Options {
                        offset: IntOrExpr::Expr(Expr::new("integer", vec![Arg::Int(1)])),
                        ..Default::default()
                    },
                    false,
                ),
                (
                    "kind",
                    Options {
                        kind: "weird",
                        ..Default::default()
                    },
                    false,
                ),
            ];
            for (name, o, with_clock) in options {
                cases += 1;
                let want = expected(get(get(want, "cases"), name));
                let got = found(
                    &artifact,
                    &statement(&values, o),
                    with_clock.then_some(&clock),
                );
                if got != want {
                    failures.push(format!(
                        "{project} owner {owner} {name}:\n got {got:?}\nwant {want:?}"
                    ));
                }
            }
        }
    }
    assert!(
        failures.is_empty(),
        "{} of {cases} cases differ:\n{}",
        failures.len(),
        failures[..failures.len().min(5)].join("\n")
    );
    assert_eq!(cases, 1900); // 190 artifacts x (9 render cases + block reads)
}
