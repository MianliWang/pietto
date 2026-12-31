//! `tests/test_sql_duckdb_emission.py`: DuckDB artifacts forged after emission (an AST that
//! keeps every SQL rule, rendered and documented afresh) fail `verify_artifact`; ASTs that
//! break a rule fail `ast_rules_hold` itself. The projects are the ones the Python tests wrote
//! through `_pietto_sql_duckdb.write` (`tests/fixtures/forge_l5fp_emit2_duckdb.json`, by
//! `stage2/prep/l5fp-emit2/duckdb_projects.py`).
//!
//! Python cases the Rust field types cannot hold are recorded `type-enforced` in the lane's
//! `ported.tsv`: a `bool` placeholder or limit (`i64`), an `int` descending or null-test flag
//! (`bool`), a literal null-tested (`DuckDBNullTest.read: Arc<DuckDBRead>`), a limit of 2**63
//! or 4.0 (`Option<i64>`), and a `list` where the rules ask for a tuple (`Vec`).

use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

use pietto_ast::ast_nodes::Ast;
use pietto_emit::_project::project_duckdb_emission::{
    _chain, _document, _labels, DuckDBArtifact, DuckDBEmission, DuckDBExecutionFacts,
    execution_facts, prepare_duckdb_live_template, verify_artifact,
};
use pietto_emit::_project::project_duckdb_sql::{
    DecimalSum, DuckDBColumn, DuckDBComparison, DuckDBComputed, DuckDBJoin, DuckDBLimit,
    DuckDBLiteral, DuckDBLogic, DuckDBNullTest, DuckDBOrderKey, DuckDBParameter, DuckDBRead,
    DuckDBSelect, Predicate, RELATION, SumForm, ast_rules_hold, render,
};
use pietto_emit::_project::project_sql_emission_cli::{POLICIES, emit_project, serialize_emission};
use pietto_emit::py::DuckDBReadOrDuckDBLiteralOrDuckDBParameter as Operand;
use pietto_emit::py::EmissionOutcomeOrDuckDBEmissionOrSQLiteEmission as Outcome;
use pietto_plan::_project::project_sql_emission_parameters::PyValue;
use pietto_plan::_project::project_sql_plan::{ProjectSQLPlan, ProjectSQLPlanRef};
use pietto_plan::_project::project_sql_plan_joins::{ProjectSQLJoinInput, ProjectSQLJoinPort};
use pietto_plan::py::ProjectSQLPlanOrProjectSQLPlanUnavailable as PlanOrUnavailable;
use pyvalue::json::{Key, Value};
use pyvalue::json_read::{Hooks, loads};
use pyvalue::{PyInt, PyStr};

use crate::forge::{Graft, field, text};
use crate::forge_l5fp_emit2::forge_l5fp_emit2::common::status_and_blockers;
use crate::graft;

/// One VERIFIED DuckDB emission of a written project, with the arena its plan lives in.
struct Emitted {
    ast: Arc<Ast>,
    outcome: Arc<DuckDBEmission>,
}

impl Emitted {
    fn artifact(&self) -> &DuckDBArtifact {
        self.outcome.artifact.as_deref().expect("an artifact")
    }

    fn plan(&self) -> Arc<ProjectSQLPlan> {
        match &self.artifact().checked.plan {
            PlanOrUnavailable::ProjectSQLPlan(plan) => plan.clone(),
            _ => panic!("the plan is unavailable"),
        }
    }

    /// `(len(plan.source_ports), adapter._labels(plan))`.
    fn shape(&self) -> (i64, Vec<String>) {
        let plan = self.plan();
        (plan.source_ports.len() as i64, _labels(&plan))
    }

    fn verifies(&self, artifact: &DuckDBArtifact) -> bool {
        verify_artifact(&self.ast, artifact).expect("verify_artifact")
    }

    /// `dataclasses.replace(artifact, **_rendered(artifact, ast))`: AST, SQL, tokens and
    /// document agree with each other; only the plan disagrees.
    fn rendered(&self, select: DuckDBSelect) -> DuckDBArtifact {
        let select = Arc::new(select);
        let (sql, tokens) = render(&select);
        let mut forged = copy(self.artifact());
        (forged.ast, forged.sql, forged.tokens) = (select, sql, tokens);
        forged.document = _document(&self.ast, &forged).expect("_document");
        forged
    }

    /// `dataclasses.replace(outcome, artifact=forged)`.
    fn with_artifact(&self, forged: DuckDBArtifact) -> DuckDBEmission {
        let outcome = &self.outcome;
        DuckDBEmission {
            status: outcome.status.clone(),
            diagnostics: outcome.diagnostics.clone(),
            artifact: Some(Arc::new(forged)),
            blockers: outcome.blockers.clone(),
            cli_errors: outcome.cli_errors.clone(),
            family: outcome.family.clone(),
        }
    }

    /// `execution.compile_query` over `emit_live` patched to return the forged outcome: the
    /// live template refuses it (`ValueError("BINDING_ARTIFACT")`, which `compile_query`
    /// reports as `PIE-R1004 BINDING_ARTIFACT`; pietto-execution's `_query.rs`).
    fn assert_binding_refused(&self, forged: DuckDBArtifact) {
        let refused = prepare_duckdb_live_template(&self.ast, &self.with_artifact(forged), &[]);
        let Err(raised) = refused else {
            panic!("the live template accepted a forged artifact")
        };
        assert_eq!(
            (raised.class, raised.message.as_str()),
            ("ValueError", "BINDING_ARTIFACT")
        );
    }
}

fn copy(a: &DuckDBArtifact) -> DuckDBArtifact {
    DuckDBArtifact {
        checked: a.checked.clone(),
        contract: a.contract.clone(),
        policy: a.policy,
        source_map: a.source_map.clone(),
        assessment: a.assessment.clone(),
        ast: a.ast.clone(),
        sql: a.sql.clone(),
        tokens: a.tokens.clone(),
        document: a.document.clone(),
        proven: Default::default(),
    }
}

/// `emission_cli.emit_project(write(...), "main.pietto", kind, "result", "duckdb",
/// "contract.json", POLICIES["preserve"], read_sources_only=True)`, VERIFIED.
fn emit(case: &str) -> Emitted {
    emit_with_body(case, None)
}

fn emit_with_body(case: &str, query: Option<&str>) -> Emitted {
    static CALLS: AtomicUsize = AtomicUsize::new(0);
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("tests/fixtures/forge_l5fp_emit2_duckdb.json");
    let data = std::fs::read_to_string(&path).expect("the DuckDB projects");
    let all = loads(&PyStr::from(data.as_str()), &mut Hooks::default()).expect("JSON");
    let project = field(&all, case);
    let root = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join(format!(
        "forge_duckdb_{}_{}",
        std::process::id(),
        CALLS.fetch_add(1, Ordering::Relaxed)
    ));
    let _ = std::fs::remove_dir_all(&root);
    std::fs::create_dir_all(&root).expect("dir");
    let Value::Object(files) = field(project, "files") else {
        panic!("files")
    };
    for (name, body) in files {
        let Key::Str(name) = name else { panic!("name") };
        let name = name.as_str().expect("UTF-8");
        let body = text(body);
        if name == "main.pietto"
            && let Some(query) = query
        {
            let (header, _) = body.split_once("table result:").unwrap();
            std::fs::write(root.join(name), format!("{header}table result:\n{query}"))
                .expect("query");
        } else {
            std::fs::write(root.join(name), body).expect("file");
        }
    }
    let (outcome, _) = emit_project(
        &PyStr::from(root.to_str().expect("UTF-8 path")),
        &PyStr::from("main.pietto"),
        &text(field(project, "kind")),
        &PyStr::from("result"),
        "duckdb",
        &PyStr::from("contract.json"),
        POLICIES[0].1,
        true,
    );
    let _ = std::fs::remove_dir_all(&root);
    let Outcome::DuckDBEmission(outcome, ast) = outcome else {
        panic!("{case}: not a DuckDB emission")
    };
    assert_eq!(outcome.status, "VERIFIED", "{case}: {:?}", outcome.blockers);
    let emitted = Emitted { ast, outcome };
    assert!(emitted.verifies(emitted.artifact()), "{case}");
    emitted
}

fn read(field: i64) -> Operand {
    Operand::DuckDBRead(Arc::new(DuckDBRead {
        extra_fields: Vec::new(),
        field: Some(field),
        function: None,
    }))
}

fn aggregate_read(field: i64, function: &str) -> Operand {
    Operand::DuckDBRead(Arc::new(DuckDBRead {
        extra_fields: Vec::new(),
        field: Some(field),
        function: Some(function.into()),
    }))
}

fn parameter(placeholder: i64, tag: &str) -> Operand {
    Operand::DuckDBParameter(Arc::new(DuckDBParameter {
        placeholder,
        tag: tag.into(),
        decimal: None,
        nullable: false,
    }))
}

fn literal(value: PyValue) -> Operand {
    Operand::DuckDBLiteral(Arc::new(DuckDBLiteral { value }))
}

fn int(value: i64) -> PyValue {
    PyValue::Int(PyInt::from(value))
}

/// 2**63.
fn beyond_64_bits() -> PyValue {
    PyValue::Int(PyInt::from_decimal(false, "9223372036854775808").expect("an int"))
}

fn column(field: i64, label: &str) -> Arc<DuckDBColumn> {
    Arc::new(DuckDBColumn {
        extra_fields: Vec::new(),
        field: Some(field),
        label: label.into(),
        function: None,
        value: None,
    })
}

fn select(columns: Vec<Arc<DuckDBColumn>>, r#where: Option<Predicate>) -> DuckDBSelect {
    DuckDBSelect {
        early: true,
        stages: None,
        relation: RELATION.into(),
        columns,
        distinct: false,
        decimal_sums: Default::default(),
        zero_sums: Default::default(),
        float_aggregates: Default::default(),
        float_keys: Default::default(),
        float_picks: Default::default(),
        r#where,
        group_by: Vec::new(),
        having: None,
        order_by: Vec::new(),
        limit: None,
        parameters: Vec::new(),
        joins: Vec::new(),
    }
}

fn labels(names: &[&str]) -> Vec<String> {
    names.iter().map(|name| (*name).into()).collect()
}

fn holds(select: DuckDBSelect, fields: i64, labels: &[String]) -> bool {
    ast_rules_hold(&select, fields, labels)
}

fn comparison(left: Operand, operator: &str, right: Operand) -> Predicate {
    Predicate::DuckDBComparison(Arc::new(DuckDBComparison {
        left,
        operator: operator.into(),
        right,
    }))
}

/// `_compare(left, right)`.
fn compare(left: Operand, right: Operand) -> Predicate {
    comparison(left, ">", right)
}

fn logic(operator: &str, operands: Vec<Predicate>) -> Predicate {
    Predicate::DuckDBLogic(Arc::new(DuckDBLogic {
        operator: operator.into(),
        operands,
    }))
}

/// `_where(predicate)`.
fn where_(predicate: Predicate) -> DuckDBSelect {
    select(vec![column(0, "id")], Some(predicate))
}

/// `_computed(operands, operator, tag, field, function)`.
fn computed(
    operands: Vec<Operand>,
    operator: &str,
    tag: &str,
    field: Option<i64>,
    function: Option<&str>,
) -> DuckDBSelect {
    let value = Arc::new(DuckDBComputed {
        decimal_inputs: Vec::new(),
        digits: None,
        operator: operator.into(),
        operands,
        tag: tag.into(),
    });
    let t = Arc::new(DuckDBColumn {
        extra_fields: Vec::new(),
        field,
        label: "t".into(),
        function: function.map(Into::into),
        value: Some(value),
    });
    select(vec![column(0, "id"), t], None)
}

fn plus(operands: Vec<Operand>) -> DuckDBSelect {
    computed(operands, "+", "Int", None, None)
}

#[test]
fn distinct_tuples_order_keys_and_bounds_keep_their_structure() {
    let names = labels(&["id"]);
    let tuples = |field: Option<i64>, name: &str, extra: Vec<i64>| {
        let mut query = select(vec![column(0, "id")], None);
        let output = Arc::make_mut(&mut query.columns[0]);
        output.function = Some(name.to_owned());
        output.field = field;
        output.extra_fields = extra;
        query
    };
    assert!(holds(
        tuples(Some(0), "count_distinct", vec![1, 2]),
        3,
        &names
    ));
    for broken in [
        tuples(None, "count_distinct", vec![]),
        tuples(None, "count_distinct", vec![0]),
        tuples(Some(0), "count_distinct", vec![2, 2]),
        tuples(Some(1), "count_distinct", vec![1]),
        tuples(Some(0), "count_distinct", vec![3]),
        tuples(Some(0), "sum", vec![1]),
    ] {
        assert!(!holds(broken, 3, &names));
    }
    let mut query = select(vec![column(0, "id")], None);
    query.order_by.push(Arc::new(DuckDBOrderKey {
        field: Some(1),
        descending: false,
        nulls_first: false,
        function: None,
        extra_fields: vec![],
        computed: None,
    }));
    assert!(holds(query.clone(), 2, &names));
    query.distinct = true;
    assert!(!holds(query, 2, &names));
    let Operand::DuckDBRead(field) = read(0) else {
        unreachable!()
    };
    let malformed = where_(Predicate::FieldTest {
        test: pietto_emit::_project::project_duckdb_sql::Test::Between,
        read: field,
        options: vec![Some(read(1))],
    });
    assert!(!holds(malformed, 2, &names));
}

#[test]
fn scalar_names_arity_and_operands_are_closed() {
    let names = labels(&["id", "t"]);
    let valid = computed(vec![read(1)], "year", "Int", None, None);
    assert!(holds(valid, 2, &names));
    for broken in [
        computed(vec![read(1)], "other", "Int", None, None),
        computed(vec![read(1)], "year", "Bool", None, None),
        computed(vec![read(1), read(1)], "year", "Int", None, None),
        computed(vec![read(2)], "year", "Int", None, None),
        computed(vec![aggregate_read(1, "sum")], "year", "Int", None, None),
        computed(
            vec![read(1), parameter(2, "Int")],
            "coalesce",
            "Int",
            None,
            None,
        ),
    ] {
        assert!(!holds(broken, 2, &names));
    }
}

#[test]
fn uuid_parameters_keep_blob_operations_out_of_the_sql_tree() {
    let uuid = || parameter(1, "UUID");
    let names = labels(&["id", "t"]);
    let mut direct = computed(vec![uuid()], "parameter", "UUID", None, None);
    assert!(holds(direct.clone(), 2, &names));
    direct.distinct = true;
    assert!(!holds(direct, 2, &names));
    for op in ["is_null", "is_not_null"] {
        let null_test = |arg| computed(vec![arg], op, "Bool", None, None);
        assert!(holds(null_test(uuid()), 2, &names));
        assert!(!holds(null_test(parameter(1, "Text")), 2, &names));
    }
    let column = |op, kind| computed(vec![read(1), uuid()], op, kind, None, None);
    assert!(holds(column("!=", "Bool"), 2, &names));
    assert!(!holds(column("<", "Bool"), 2, &names));
    assert!(holds(column("same_value", "Bool"), 2, &names));
    assert!(holds(column("coalesce", "UUID"), 2, &names));
    assert!(!holds(column("coalesce", "Text"), 2, &names));
    assert!(!holds(column("concat", "Text"), 2, &names));
    let predicate = |op| where_(comparison(uuid(), op, read(1)));
    assert!(holds(predicate("="), 2, &labels(&["id"])));
    assert!(!holds(predicate(">"), 2, &labels(&["id"])));
}

/// tests/test_sql_duckdb_emission.py::test_the_sql_rules_refuse_a_broken_predicate
///
/// `placeholder_true`, `null_test_of_a_literal`, `null_test_flag` and `operand_list` are type-enforced
/// (module doc).
#[test]
fn test_the_sql_rules_refuse_a_broken_predicate() {
    let id = labels(&["id"]);
    let read1 = || read(1);
    let parameter1 = || parameter(1, "Int");
    let lit = |value: PyValue| compare(read1(), literal(value));
    assert!(holds(where_(compare(read1(), parameter1())), 5, &id));
    let surrogate = PyStr::from_code_points([0xD800]).expect("a lone surrogate");
    let cases: Vec<(&str, Predicate)> = vec![
        ("first_placeholder_2", compare(read1(), parameter(2, "Int"))),
        (
            "placeholder_two_types",
            logic(
                "AND",
                vec![
                    compare(read1(), parameter1()),
                    compare(read1(), parameter(1, "Text")),
                ],
            ),
        ),
        (
            "placeholder_decimal",
            compare(read1(), parameter(1, "Decimal")),
        ),
        ("nul_literal", lit(PyValue::Str(PyStr::from("a\0b")))),
        ("surrogate_literal", lit(PyValue::Str(surrogate))),
        ("int_beyond_64_bits", lit(beyond_64_bits())),
        ("infinite_float", lit(PyValue::Float(f64::INFINITY))),
        ("bytes_literal", lit(PyValue::Other)),
        ("two_constants", compare(parameter1(), literal(int(3)))),
        (
            "aggregate_in_where",
            compare(aggregate_read(1, "max"), parameter1()),
        ),
        ("field_beyond_the_source", compare(read(5), parameter1())),
        ("other_operator", comparison(read1(), "==", parameter1())),
        (
            "not_of_two",
            logic(
                "NOT",
                vec![
                    compare(read1(), parameter1()),
                    compare(read1(), parameter1()),
                ],
            ),
        ),
        (
            "and_of_one",
            logic("AND", vec![compare(read1(), parameter1())]),
        ),
        (
            "xor",
            logic(
                "XOR",
                vec![
                    compare(read1(), parameter1()),
                    compare(read1(), parameter1()),
                ],
            ),
        ),
    ];
    assert!(holds(where_(compare(read1(), read(0))), 5, &id));
    for (case, predicate) in cases {
        assert!(!holds(where_(predicate), 5, &id), "{case}");
    }
}

/// tests/test_sql_duckdb_emission.py::test_the_sql_rules_refuse_broken_arithmetic
///
/// `placeholder_true` and `operand_list` are type-enforced (module doc).
#[test]
fn test_the_sql_rules_refuse_broken_arithmetic() {
    let names = labels(&["id", "t"]);
    let p = || parameter(1, "Int");
    let float_read = || read(4);
    assert!(holds(plus(vec![read(1), p()]), 5, &names));
    assert!(holds(
        computed(vec![float_read()], "-", "Float", None, None),
        5,
        &names
    ));
    let cases: Vec<(&str, DuckDBSelect)> = vec![
        (
            "field_beside_value",
            computed(vec![read(1), p()], "+", "Int", Some(1), None),
        ),
        (
            "function_beside_value",
            computed(vec![read(1), p()], "+", "Int", None, Some("sum")),
        ),
        (
            "bool_in_int",
            plus(vec![read(1), literal(PyValue::Bool(true))]),
        ),
        (
            "float_in_int",
            plus(vec![read(1), literal(PyValue::Float(1.0))]),
        ),
        (
            "int_beyond_64_bits",
            plus(vec![read(1), literal(beyond_64_bits())]),
        ),
        (
            "int_parameter_in_float",
            computed(vec![float_read(), p()], "+", "Float", None, None),
        ),
        (
            "first_placeholder_2",
            plus(vec![read(1), parameter(2, "Int")]),
        ),
        (
            "aggregate_operand",
            plus(vec![aggregate_read(1, "max"), p()]),
        ),
        ("field_beyond_the_source", plus(vec![read(5), p()])),
        ("no_read", plus(vec![literal(int(1)), p()])),
        ("int_sign", computed(vec![read(1)], "-", "Int", None, None)),
        (
            "division",
            computed(vec![read(1), p()], "/", "Int", None, None),
        ),
    ];
    assert_eq!(cases.len(), 14 - 2);
    for (case, broken) in cases {
        assert!(!holds(broken, 5, &names), "{case}");
    }
}

/// tests/test_sql_duckdb_emission.py::test_a_forged_arithmetic_column_is_refused
#[test]
fn test_a_forged_arithmetic_column_is_refused() {
    let emitted = emit("arithmetic");
    let artifact = emitted.artifact();
    let first = &artifact.ast.columns[0];
    let value = first.value.as_ref().expect("an arithmetic column");
    let value = Arc::new(DuckDBComputed {
        operator: "-".into(),
        ..(**value).clone()
    });
    let mut columns = artifact.ast.columns.clone();
    columns[0] = Arc::new(DuckDBColumn {
        value: Some(value),
        ..(**first).clone()
    });
    let ast = DuckDBSelect {
        columns,
        ..(*artifact.ast).clone()
    };
    let (_, names) = emitted.shape();
    assert!(holds(ast.clone(), 5, &names), "len(FIELDS) is 5");
    assert!(!emitted.verifies(&emitted.rendered(ast)));
    let widened = replace_once(&artifact.document, br#""max":"1005""#, br#""max":"1006""#);
    assert_ne!(widened, artifact.document);
    let mut forged = copy(artifact);
    forged.document = widened;
    assert!(!emitted.verifies(&forged));
}

/// `bytes.replace(old, new, 1)`.
fn replace_once(bytes: &[u8], old: &[u8], new: &[u8]) -> Vec<u8> {
    match bytes.windows(old.len()).position(|window| window == old) {
        Some(at) => [&bytes[..at], new, &bytes[at + old.len()..]].concat(),
        None => bytes.to_vec(),
    }
}

/// `bytes.replace(old, new)`.
fn replace_all(bytes: &[u8], old: &[u8], new: &[u8]) -> Vec<u8> {
    let mut out = Vec::new();
    let mut at = 0;
    while at < bytes.len() {
        if bytes[at..].starts_with(old) {
            out.extend_from_slice(new);
            at += old.len();
        } else {
            out.push(bytes[at]);
            at += 1;
        }
    }
    out
}

fn with_where(ast: &DuckDBSelect, predicate: Predicate) -> DuckDBSelect {
    DuckDBSelect {
        r#where: Some(predicate),
        ..ast.clone()
    }
}

fn comparison_of(predicate: &Predicate) -> &DuckDBComparison {
    match predicate {
        Predicate::DuckDBComparison(comparison) => comparison,
        other => panic!("not a comparison: {other:?}"),
    }
}

fn logic_of(predicate: &Predicate) -> &DuckDBLogic {
    match predicate {
        Predicate::DuckDBLogic(logic) => logic,
        other => panic!("not a logic node: {other:?}"),
    }
}

fn with_operator(predicate: &Predicate, operator: &str) -> Predicate {
    match predicate {
        Predicate::DuckDBLogic(node) => Predicate::DuckDBLogic(Arc::new(DuckDBLogic {
            operator: operator.into(),
            ..(**node).clone()
        })),
        Predicate::DuckDBComparison(node) => {
            Predicate::DuckDBComparison(Arc::new(DuckDBComparison {
                operator: operator.into(),
                ..(**node).clone()
            }))
        }
        _ => panic!("expected a logic or comparison node"),
    }
}

fn with_operands(predicate: &Predicate, operands: Vec<Predicate>) -> Predicate {
    logic(&logic_of(predicate).operator, operands)
}

/// `FORGERIES` of `test_a_forged_artifact_is_refused`, in its order.
const FORGERIES: &[&str] = &[
    "sql",
    "ast",
    "tokens",
    "document",
    "column_read",
    "operator",
];

#[test]
fn staged_emission_binds_the_exact_plan_and_token_origins() {
    let read = |direction| {
        emit_with_body(
            "literal_amount",
            Some(&format!(
                "    from orders\n    select n = row_number() window(order by id {direction})\n"
            )),
        )
    };
    let first = read("asc");
    let other = read("desc");
    let original = first.artifact();
    let substituted = first.rendered((*other.artifact().ast).clone());
    assert_ne!(substituted.sql, original.sql);
    assert!(!first.verifies(&substituted));
    first.assert_binding_refused(substituted);

    let mut edited = copy(original);
    edited.tokens.swap(0, 1);
    assert!(!first.verifies(&edited));
    first.assert_binding_refused(edited);

    let mut edited = copy(original);
    edited.document = replace_once(&edited.document, b"row_number", b"dense_rank");
    assert!(!first.verifies(&edited));
    first.assert_binding_refused(edited);
}

/// The marks of a `Float` that stands for equal rows are the plan's: a key marked or unmarked is
/// refused also where no calculation reads it, so that the SQL does not show the mark.
#[test]
fn the_marks_of_one_zero_bind_the_plan() {
    let body = "    from orders\n    group by price\n    select price, n = count()\n";
    let emitted = emit_with_body("literal_price", Some(body));
    let ast = &emitted.artifact().ast;
    assert_eq!((ast.float_keys.len(), ast.float_picks.len()), (1, 1));
    let (keys, picks) = (ast.float_keys.clone(), ast.float_picks.clone());
    for (float_keys, float_picks, shown) in [
        (keys.clone(), picks.clone(), true),
        (Default::default(), picks, true),
        (keys, Default::default(), false),
    ] {
        let genuine = float_keys == ast.float_keys && float_picks == ast.float_picks;
        let forged = emitted.rendered(DuckDBSelect {
            float_keys,
            float_picks,
            ..(**ast).clone()
        });
        assert_eq!(forged.sql == emitted.artifact().sql, shown);
        assert_eq!(emitted.verifies(&forged), genuine);
    }
}

/// A stage read twice is fenced and one read once is not, and the stage that `where`
/// writes selects only the field that the next stage reads: a flipped fence or a column
/// that no later stage reads fails `verify_artifact`.
#[test]
fn staged_fences_and_columns_bind_their_bytes() {
    let emitted = emit_with_body(
        "literal_amount",
        Some(
            "    union all base, base\n\ntable base:\n    from orders\n    where ok\n    select id\n",
        ),
    );
    let sql = &emitted.artifact().sql;
    let mutants: [(&[u8], &[u8]); 3] = [
        (b" AS MATERIALIZED (", b" AS ("),
        (b" AS (", b" AS MATERIALIZED ("),
        (b"SELECT \"c0\" AS", b"SELECT \"c3\" AS \"f0\", \"c0\" AS"),
    ];
    for (old, new) in mutants {
        assert!(
            sql.windows(old.len()).any(|w| w == old),
            "{}",
            String::from_utf8_lossy(sql)
        );
        let mut edited = copy(emitted.artifact());
        edited.sql = replace_once(sql, old, new);
        assert!(!emitted.verifies(&edited));
        emitted.assert_binding_refused(edited);
    }
}

/// A value of a row whose test fails is computed where another condition reads it, and an `in` tests
/// the options before one that can fail first: a mutant that withholds the value, that asks the test
/// without the `TRY` or that leaves out a row with an earlier option fails `verify_artifact`.
#[test]
fn a_held_value_binds_what_a_failing_test_gives() {
    let mutants: [(&str, &[u8], &[u8]); 3] = [
        (
            "100 / g.amount > 5",
            b" IS TRUE), TRUE)",
            b" IS TRUE), FALSE)",
        ),
        ("100 / g.amount > 5", b"coalesce(TRY(", b"coalesce(("),
        (
            "g.amount in (1, 100 / g.amount)",
            b" THEN TRUE ELSE ",
            b" THEN FALSE ELSE ",
        ),
    ];
    for (test, old, new) in mutants {
        let emitted = emit_with_body(
            "literal_amount",
            Some(&format!(
                "    from g\n    inner join orders on orders.id == g.v\n    where {test}\n    \
                 select id = g.id\n\ntable g:\n    from orders\n    \
                 select id, amount, v = 100 / (amount + 1)\n"
            )),
        );
        let sql = &emitted.artifact().sql;
        let mut edited = copy(emitted.artifact());
        edited.sql = replace_once(sql, old, new);
        assert_ne!(edited.sql, *sql, "{}", String::from_utf8_lossy(sql));
        assert!(!emitted.verifies(&edited));
        emitted.assert_binding_refused(edited);
    }
}

/// tests/test_sql_duckdb_emission.py::test_a_forged_artifact_is_refused
#[test]
fn test_a_forged_artifact_is_refused() {
    let emitted = emit("verified");
    let artifact = emitted.artifact();
    let (fields, names) = emitted.shape();
    for forgery in FORGERIES {
        let forged = match *forgery {
            "sql" => DuckDBArtifact {
                sql: replace_all(&artifact.sql, b">=", b"<="),
                ..copy(artifact)
            },
            "ast" => {
                let mut columns = artifact.ast.columns.clone();
                columns.reverse();
                DuckDBArtifact {
                    ast: Arc::new(DuckDBSelect {
                        columns,
                        ..(*artifact.ast).clone()
                    }),
                    ..copy(artifact)
                }
            }
            "tokens" => DuckDBArtifact {
                tokens: artifact.tokens[1..].to_vec(),
                ..copy(artifact)
            },
            "document" => DuckDBArtifact {
                document: replace_once(&artifact.document, br#""id""#, br#""ID""#),
                ..copy(artifact)
            },
            // `_column_read`: the first result column reads c1 (amount), still labelled id.
            "column_read" => {
                let mut columns = artifact.ast.columns.clone();
                columns[0] = Arc::new(DuckDBColumn {
                    extra_fields: Vec::new(),
                    field: Some(1),
                    ..(*columns[0]).clone()
                });
                emitted.rendered(DuckDBSelect {
                    columns,
                    ..(*artifact.ast).clone()
                })
            }
            // `_operator`.
            _ => {
                let condition = artifact.ast.r#where.as_ref().expect("a WHERE");
                emitted.rendered(with_where(&artifact.ast, with_operator(condition, "<=")))
            }
        };
        assert!(
            emitted.verifies(artifact) && !emitted.verifies(&forged),
            "{forgery}"
        );
        if matches!(*forgery, "column_read" | "operator") {
            // Every check but the AST's correspondence with the plan holds.
            assert!(ast_rules_hold(&forged.ast, fields, &names), "{forgery}");
            assert_eq!(render(&forged.ast).0, forged.sql, "{forgery}");
            let documented = _document(&emitted.ast, &forged).expect("_document");
            assert_eq!(documented, forged.document, "{forgery}");
        }
        let outcome = Outcome::DuckDBEmission(
            Arc::new(emitted.with_artifact(copy(&forged))),
            emitted.ast.clone(),
        );
        let bytes = serialize_emission(&outcome);
        let text = std::str::from_utf8(&bytes).expect("UTF-8");
        let document = loads(&PyStr::from(text), &mut Hooks::default()).expect("JSON");
        assert_eq!(
            status_and_blockers(&document),
            (
                "BLOCKED".into(),
                vec![(
                    "PIE-B1008".into(),
                    "internal_artifact_correspondence".into()
                )]
            ),
            "{forgery}"
        );
        emitted.assert_binding_refused(forged);
    }
}

/// tests/test_sql_duckdb_emission.py::test_a_forged_predicate_is_refused
#[test]
fn test_a_forged_predicate_is_refused() {
    let emitted = emit("predicated");
    let artifact = emitted.artifact();
    let (_, names) = emitted.shape();
    let condition = artifact.ast.r#where.as_ref().expect("a WHERE");
    let [left, right] = logic_of(condition).operands.as_slice() else {
        panic!("two operands")
    };
    let right_operands = &logic_of(right).operands;
    let [first, last] = right_operands.as_slice() else {
        panic!("two operands")
    };
    let first_operands = &logic_of(first).operands;
    let Predicate::DuckDBNullTest(tested) = &first_operands[1] else {
        panic!("a null test")
    };
    let last_comparison = comparison_of(last);
    let forgeries = [
        with_operator(condition, "AND"),
        with_operands(condition, vec![with_operator(left, "AND"), right.clone()]),
        with_operands(
            condition,
            vec![
                left.clone(),
                with_operands(
                    right,
                    vec![
                        first.clone(),
                        Predicate::DuckDBComparison(Arc::new(DuckDBComparison {
                            right: literal(int(-4)),
                            ..last_comparison.clone()
                        })),
                    ],
                ),
            ],
        ),
        with_operands(
            condition,
            vec![
                left.clone(),
                with_operands(
                    right,
                    vec![
                        with_operands(
                            first,
                            vec![
                                first_operands[0].clone(),
                                Predicate::DuckDBNullTest(Arc::new(DuckDBNullTest {
                                    negated: true,
                                    ..(**tested).clone()
                                })),
                            ],
                        ),
                        last.clone(),
                    ],
                ),
            ],
        ),
    ];
    for (index, forged) in forgeries.into_iter().enumerate() {
        let ast = with_where(&artifact.ast, forged);
        assert!(holds(ast.clone(), 5, &names), "forgery {index}");
        assert!(!emitted.verifies(&emitted.rendered(ast)), "forgery {index}");
    }
}

/// tests/test_sql_duckdb_emission.py::test_a_literal_of_another_type_or_sign_is_refused
///
/// `ast == artifact.ast` (Python's `True == 1 == 1.0`) has no Rust form: the AST types define
/// no equality; the rules and the refusal are asserted.
#[test]
fn test_a_literal_of_another_type_or_sign_is_refused() {
    let cases: [(&str, Vec<PyValue>); 3] = [
        (
            "literal_amount",
            vec![PyValue::Bool(true), PyValue::Float(1.0)],
        ),
        ("literal_price", vec![PyValue::Float(0.0)]),
        ("literal_ok", vec![int(1), PyValue::Float(1.0)]),
    ];
    let mut last = None;
    for (case, values) in cases {
        let emitted = emit(case);
        let artifact = emitted.artifact();
        let (_, names) = emitted.shape();
        let condition = artifact.ast.r#where.as_ref().expect("a WHERE");
        for value in values {
            let forged = Predicate::DuckDBComparison(Arc::new(DuckDBComparison {
                right: literal(value.clone()),
                ..comparison_of(condition).clone()
            }));
            let ast = with_where(&artifact.ast, forged);
            assert!(holds(ast.clone(), 5, &names), "{case}: {value:?}");
            let forged = emitted.rendered(ast);
            assert!(!emitted.verifies(&forged), "{case}: {value:?}");
            last = Some(forged);
        }
        if case == "literal_ok" {
            emitted.assert_binding_refused(last.take().expect("a forgery"));
        }
    }
}

/// `dataclasses.replace(join, ...)`.
fn join(
    base: &DuckDBJoin,
    kind: Option<&str>,
    start: Option<i64>,
    on: Option<Vec<(i64, i64, bool)>>,
) -> Arc<DuckDBJoin> {
    Arc::new(DuckDBJoin {
        kind: kind.map_or_else(|| base.kind.clone(), Into::into),
        start: start.unwrap_or(base.start),
        asof: base.asof,
        on: on.unwrap_or_else(|| base.on.clone()),
    })
}

/// tests/test_sql_duckdb_emission.py::test_a_forged_join_is_refused
///
/// `on=[(1, 5)]` and `joins=[first, second]` (a list where the rules ask for a tuple) are
/// type-enforced (`Vec`).
#[test]
fn test_a_forged_join_is_refused() {
    let emitted = emit("joined");
    let artifact = emitted.artifact();
    let ast = &artifact.ast;
    let (fields, names) = emitted.shape();
    assert!(fields == 11 && ast_rules_hold(ast, fields, &names));
    let [first, second] = ast.joins.as_slice() else {
        panic!("two joins")
    };
    let joins = |joins: Vec<Arc<DuckDBJoin>>| DuckDBSelect {
        joins,
        ..(**ast).clone()
    };
    let reversed: Vec<(i64, i64, bool)> = first.on.iter().rev().copied().collect();
    let null_safe: Vec<_> = first.on.iter().map(|&(a, b, _)| (a, b, true)).collect();
    let asof = |base: &DuckDBJoin| {
        Arc::new(DuckDBJoin {
            asof: true,
            ..base.clone()
        })
    };
    // The forged ASOF asks for a generated ANY subject absent from the
    // original plan. No document may be assembled for this AST.
    let mut changed = copy(artifact);
    changed.ast = Arc::new(joins(vec![asof(first), second.clone()]));
    (changed.sql, changed.tokens) = render(&changed.ast);
    assert!(ast_rules_hold(&changed.ast, fields, &names));
    assert!(_document(&emitted.ast, &changed).is_err());
    assert!(!emitted.verifies(&changed));
    let forged = [
        joins(vec![join(first, Some("LEFT"), None, None), second.clone()]),
        joins(vec![join(first, Some("RIGHT"), None, None), second.clone()]),
        joins(vec![join(first, Some("FULL"), None, None), second.clone()]),
        joins(vec![
            join(first, Some("CROSS"), None, Some(vec![])),
            second.clone(),
        ]),
        joins(vec![first.clone(), join(second, Some("INNER"), None, None)]),
        joins(vec![
            join(first, None, None, Some(reversed)),
            second.clone(),
        ]),
        joins(vec![
            join(first, None, None, Some(null_safe.clone())),
            second.clone(),
        ]),
        joins(vec![
            join(first, None, None, Some(first.on[..1].to_vec())),
            second.clone(),
        ]),
        joins(vec![
            first.clone(),
            join(second, None, None, Some(vec![(0, 8, false)])),
        ]),
        joins(vec![
            first.clone(),
            join(second, None, None, Some(vec![(9, 0, false)])),
        ]),
        // Its fields then belong to the first JOIN's input.
        joins(vec![first.clone()]),
    ];
    for (index, select) in forged.into_iter().enumerate() {
        assert!(holds(select.clone(), fields, &names), "forgery {index}");
        assert!(
            !emitted.verifies(&emitted.rendered(select)),
            "forgery {index}"
        );
    }
    let on = |pairs: Vec<(i64, i64, bool)>| {
        joins(vec![join(first, None, None, Some(pairs)), second.clone()])
    };
    let broken = [
        joins(vec![asof(first), asof(second)]),
        joins(vec![
            asof(&join(first, None, None, Some(null_safe))),
            second.clone(),
        ]),
        joins(vec![
            asof(&join(first, Some("FULL"), None, None)),
            second.clone(),
        ]),
        joins(vec![join(first, Some("CROSS"), None, None), second.clone()]),
        joins(vec![
            join(first, Some("NATURAL"), None, None),
            second.clone(),
        ]),
        joins(vec![join(first, None, Some(0), None), second.clone()]),
        joins(vec![first.clone(), join(second, None, Some(5), None)]),
        joins(vec![first.clone(), join(second, None, Some(11), None)]),
        on(vec![]),
        on(vec![(5, 6, false)]),
        on(vec![(0, 1, false)]),
        on(vec![(1, 8, false)]),
        // One side of an equality in a later input, or before the first.
        on(vec![(6, 9, false)]),
        on(vec![(-1, 6, false)]),
    ];
    for (index, select) in broken.into_iter().enumerate() {
        assert!(!holds(select, fields, &names), "broken {index}");
    }
}

fn order_key(
    base: &DuckDBOrderKey,
    field: Option<i64>,
    function: Option<Option<&str>>,
    descending: Option<bool>,
) -> Arc<DuckDBOrderKey> {
    Arc::new(DuckDBOrderKey {
        computed: None,
        extra_fields: Vec::new(),
        field: field.or(base.field),
        function: function.map_or_else(|| base.function.clone(), |f| f.map(Into::into)),
        descending: descending.unwrap_or(base.descending),
        nulls_first: base.nulls_first,
    })
}

/// tests/test_sql_duckdb_emission.py::test_a_forged_grouped_artifact_is_refused
///
/// `descending=1`, `order_by=list(...)`, and a limit of 2**63, True or 4.0 are type-enforced
/// (module doc).
#[test]
fn test_a_forged_grouped_artifact_is_refused() {
    let emitted = emit("ordered");
    let artifact = emitted.artifact();
    let ast = &*artifact.ast;
    let (fields, names) = emitted.shape();
    let with_function = |columns: &[Arc<DuckDBColumn>], at: usize, function: &str| {
        let mut columns = columns.to_vec();
        columns[at] = Arc::new(DuckDBColumn {
            function: Some(function.into()),
            ..(*columns[at]).clone()
        });
        columns
    };
    let having = ast.having.as_ref().expect("a HAVING");
    let having_comparison = comparison_of(having);
    let Operand::DuckDBRead(having_read) = &having_comparison.left else {
        panic!("a read")
    };
    let with_left = |left: Operand| {
        Some(Predicate::DuckDBComparison(Arc::new(DuckDBComparison {
            left,
            ..having_comparison.clone()
        })))
    };
    let read_with = |function: &str| {
        Operand::DuckDBRead(Arc::new(DuckDBRead {
            function: Some(function.into()),
            ..(**having_read).clone()
        }))
    };
    let first = &ast.order_by[0];
    let rest = &ast.order_by[1..];
    let order = |key: Arc<DuckDBOrderKey>| [vec![key], rest.to_vec()].concat();
    let mut reversed_groups = ast.group_by.clone();
    reversed_groups.reverse();
    let mut reversed_order = ast.order_by.clone();
    reversed_order.reverse();
    let total = |scale| DecimalSum {
        precision: 38,
        scale,
        form: SumForm::Own,
    };
    // A plausible Decimal scale cannot turn the checked Int sum into a native one.
    let uncast = DuckDBSelect {
        decimal_sums: [(1, total(2))].into(),
        ..ast.clone()
    };
    assert!(holds(uncast.clone(), fields, &names));
    let forged_sum = emitted.rendered(uncast);
    assert!(!emitted.verifies(&forged_sum));
    emitted.assert_binding_refused(forged_sum);
    let forged = [
        DuckDBSelect {
            columns: with_function(&ast.columns, 5, "max"),
            ..ast.clone()
        },
        DuckDBSelect {
            group_by: reversed_groups,
            ..ast.clone()
        },
        DuckDBSelect {
            having: with_left(read_with("max")),
            ..ast.clone()
        },
        DuckDBSelect {
            having: Some(with_operator(having, "<=")),
            ..ast.clone()
        },
        DuckDBSelect {
            order_by: reversed_order,
            ..ast.clone()
        },
        DuckDBSelect {
            order_by: order(order_key(first, None, None, Some(false))),
            ..ast.clone()
        },
        DuckDBSelect {
            order_by: order(order_key(first, None, Some(Some("max")), None)),
            ..ast.clone()
        },
        DuckDBSelect {
            order_by: Vec::new(),
            ..ast.clone()
        },
        DuckDBSelect {
            limit: Some(DuckDBLimit::Static(5)),
            ..ast.clone()
        },
        DuckDBSelect {
            limit: None,
            ..ast.clone()
        },
        // The zero of a Float that no rule of the plan asks to write as one.
        DuckDBSelect {
            float_picks: [0].into(),
            ..ast.clone()
        },
    ];
    for (index, select) in forged.into_iter().enumerate() {
        assert!(holds(select.clone(), fields, &names), "forgery {index}");
        assert!(
            !emitted.verifies(&emitted.rendered(select)),
            "forgery {index}"
        );
    }
    let broken = [
        DuckDBSelect {
            decimal_sums: [(1, total(39))].into(),
            ..ast.clone()
        },
        DuckDBSelect {
            decimal_sums: [(2, total(2))].into(),
            ..ast.clone()
        },
        DuckDBSelect {
            columns: with_function(&ast.columns, 2, "sum"),
            ..ast.clone()
        },
        DuckDBSelect {
            group_by: ast.group_by[..1].to_vec(),
            ..ast.clone()
        },
        DuckDBSelect {
            having: with_left(read(0)),
            ..ast.clone()
        },
        DuckDBSelect {
            having: with_left(read_with("avg")),
            ..ast.clone()
        },
        DuckDBSelect {
            group_by: Vec::new(),
            having: None,
            ..ast.clone()
        },
        DuckDBSelect {
            order_by: order(order_key(first, Some(1), Some(None), None)),
            ..ast.clone()
        },
        DuckDBSelect {
            order_by: order(order_key(first, None, Some(Some("avg")), None)),
            ..ast.clone()
        },
        DuckDBSelect {
            limit: Some(DuckDBLimit::Static(-1)),
            ..ast.clone()
        },
        DuckDBSelect {
            float_picks: [ast.columns.len()].into(),
            ..ast.clone()
        },
        DuckDBSelect {
            float_keys: [fields].into(),
            ..ast.clone()
        },
    ];
    for (index, select) in broken.into_iter().enumerate() {
        assert!(!holds(select, fields, &names), "broken {index}");
    }
    // An aggregate order key needs a grouped statement.
    let ungrouped = |key: DuckDBOrderKey| DuckDBSelect {
        order_by: vec![Arc::new(key)],
        ..select(vec![column(0, "id")], None)
    };
    let id = labels(&["id"]);
    let key = |function: Option<&str>, descending| DuckDBOrderKey {
        computed: None,
        extra_fields: Vec::new(),
        field: Some(0),
        function: function.map(Into::into),
        descending,
        nulls_first: false,
    };
    assert!(!holds(ungrouped(key(Some("max"), false)), fields, &id));
    assert!(holds(ungrouped(key(None, true)), fields, &id));
}

/// The type and the form of each Decimal sum follow from the digits, the declared bounds and the
/// rows of its field: a wide sum of both signs in DuckDB's own `sum`, or any other type, binds no
/// plan, though the statement and its document agree with each other.
#[test]
fn a_forged_decimal_sum_is_refused() {
    let emitted = emit("decimal_sums");
    let ast = &*emitted.artifact().ast;
    let sum = |precision, scale, form| DecimalSum {
        precision,
        scale,
        form,
    };
    let proved = [
        (1, sum(38, 2, SumForm::Signs(30))),
        (2, sum(31, 2, SumForm::Own)),
        (3, sum(38, 2, SumForm::Own)),
    ];
    assert_eq!(ast.decimal_sums, proved.into());
    let forged = [
        (1, sum(38, 2, SumForm::Own)),
        (1, sum(38, 2, SumForm::Halves)),
        (1, sum(38, 2, SumForm::Signs(38))),
        (1, sum(38, 3, SumForm::Signs(30))),
        (2, sum(38, 2, SumForm::Signs(38))),
        (2, sum(38, 2, SumForm::Own)),
        (2, sum(32, 2, SumForm::Own)),
        (3, sum(38, 2, SumForm::Signs(38))),
    ];
    for (field, other) in forged {
        let mut decimal_sums = ast.decimal_sums.clone();
        decimal_sums.insert(field, other);
        let forged = emitted.rendered(DuckDBSelect {
            decimal_sums,
            ..ast.clone()
        });
        assert!(!emitted.verifies(&forged), "{field}: {other:?}");
        emitted.assert_binding_refused(forged);
    }
}

/// tests/test_sql_duckdb_emission.py::test_a_read_whose_ports_do_not_carry_its_fields_chains_nothing
///
/// Python reads the plan of `execution.compile_query`'s template; it is the plan the emission
/// verified (`emit_project`, the same selection and contract).
#[test]
fn test_a_read_whose_ports_do_not_carry_its_fields_chains_nothing() {
    let emitted = emit("twin_joined");
    let plan = emitted.plan();
    assert!(_chain(&emitted.ast, &plan).is_some());
    let [first, read] = plan.join_inputs.as_slice() else {
        panic!("two join inputs")
    };
    let port = |r#ref: &Arc<ProjectSQLPlanRef>| {
        (plan.join_ports.iter())
            .find(|port| Arc::ptr_eq(&port.r#ref, r#ref))
            .expect("a port")
    };
    let moved = Arc::new(graft!(
        **port(&read.ports[0]),
        field = port(&read.ports[1]).field.clone()
    ));
    let input = |ports| vec![first.clone(), Arc::new(graft!(**read, ports = ports))];
    let mut reversed = read.ports.clone();
    reversed.reverse();
    let forged = [
        graft!(*plan, join_inputs = input(reversed)),
        graft!(
            *plan,
            join_inputs = input(read.ports[..read.ports.len() - 1].to_vec())
        ),
        graft!(
            *plan,
            join_ports = (plan.join_ports.iter())
                .map(|p| if Arc::ptr_eq(&p.r#ref, &moved.r#ref) {
                    moved.clone()
                } else {
                    p.clone()
                })
                .collect()
        ),
    ];
    for (index, forged) in forged.iter().enumerate() {
        assert!(_chain(&emitted.ast, forged).is_none(), "forgery {index}");
    }
}

impl Graft for ProjectSQLJoinInput {
    fn forge_copy(&self) -> Self {
        Self {
            r#ref: self.r#ref.clone(),
            join: self.join.clone(),
            ordinal: self.ordinal,
            source: self.source.clone(),
            producer: self.producer.clone(),
            predecessor: self.predecessor.clone(),
            binding_use: self.binding_use.clone(),
            ports: self.ports.clone(),
        }
    }
}

impl Graft for ProjectSQLJoinPort {
    fn forge_copy(&self) -> Self {
        Self {
            r#ref: self.r#ref.clone(),
            block: self.block.clone(),
            kind: self.kind,
            position: self.position,
            input: self.input.clone(),
            source: self.source.clone(),
            original: self.original.clone(),
            field: self.field.clone(),
            key: self.key.clone(),
            nulling: self.nulling.clone(),
        }
    }
}

/// `execution_facts(prepare_duckdb_live_template(outcome))` of every project: the result
/// columns, header parameters and placeholders the 0.2.3 oracle gives
/// (`stage2/prep/mutgap-core3/dump_duckdb_facts.py` -> `duckdb_execution_facts.json`).
#[test]
fn execution_facts_match_the_oracle() {
    type Column = (String, String, bool, Option<(i64, i64)>);
    let columns = |items: &[Column]| -> String {
        (items.iter())
            .map(|(label, tag, nullable, pair)| {
                let pair = pair.map_or_else(|| "-".to_owned(), |(p, s)| format!("{p},{s}"));
                format!("{label}:{tag}:{nullable}:{pair}")
            })
            .collect::<Vec<_>>()
            .join(";")
    };
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("tests/fixtures/duckdb_execution_facts.json");
    let data = std::fs::read_to_string(&path).expect("the facts");
    let all = loads(&PyStr::from(data.as_str()), &mut Hooks::default()).expect("JSON");
    let Value::Object(cases) = &all else {
        panic!("cases")
    };
    assert_eq!(cases.len(), 9);
    for (case, want) in cases {
        let Key::Str(case) = case else { panic!("case") };
        let case = case.as_str().expect("UTF-8");
        let facts = facts(&emit(case));
        let placeholders: Vec<String> = facts.placeholders.iter().map(i64::to_string).collect();
        let got = [
            columns(&facts.result),
            columns(&facts.parameters),
            placeholders.join(","),
        ];
        let want = ["result", "parameters", "placeholders"].map(|key| text(field(want, key)));
        assert_eq!(got, want, "{case}");
    }
}

/// `execution_facts` of an emission's live template.
fn facts(emitted: &Emitted) -> Arc<DuckDBExecutionFacts> {
    let template = prepare_duckdb_live_template(&emitted.ast, &emitted.outcome, &[])
        .expect("a live template")
        .expect("VERIFIED");
    execution_facts(&emitted.ast, &template).expect("the facts")
}

/// The numbers k of the columns `"c<k>"` that `sql` names, in order and once each.
fn captured(sql: &str) -> Vec<i64> {
    let numbers: std::collections::BTreeSet<i64> = (sql.split('"'))
        .filter_map(|name| name.strip_prefix('c')?.parse().ok())
        .collect();
    numbers.into_iter().collect()
}

/// Each source's facts hold the fields that the statement reads and no other, whether the SQL
/// has one stage or several: their numbers are those of the captured columns that it names.
#[test]
fn execution_facts_hold_the_fields_that_the_statement_reads() {
    /// A case, the body that replaces its query's, and the fields read of each source.
    type Body = (
        &'static str,
        Option<&'static str>,
        &'static [&'static [&'static str]],
    );
    let bodies: [Body; 9] = [
        (
            "joined",
            None,
            &[&["id", "amount", "note"], &["id", "name"], &["id", "rate"]],
        ),
        ("verified", None, &[&["id", "amount", "price"]]),
        (
            "literal_amount",
            Some("    from orders\n    select note\n"),
            &[&["note"]],
        ),
        (
            "literal_amount",
            Some("    from orders\n    select n = count()\n"),
            &[&[]],
        ),
        (
            "literal_amount",
            Some(
                "    from wide\n    select id\n\ntable wide:\n    from orders\n    where ok\n    select id, note, price\n",
            ),
            &[&["id", "ok"]],
        ),
        (
            "literal_amount",
            Some(
                "    from wide\n    select n = count()\n\ntable wide:\n    from orders\n    select id, note\n",
            ),
            &[&[]],
        ),
        (
            "literal_amount",
            Some(
                "    from wide\n    select n = count()\n\ntable wide:\n    from orders\n    select distinct ok, note\n",
            ),
            &[&["note", "ok"]],
        ),
        (
            "literal_amount",
            Some(
                "    from top\n    select id\n\ntable top:\n    from orders\n    select id, note\n    order by price, id\n    limit 2\n",
            ),
            &[&["id", "price"]],
        ),
        (
            "literal_amount",
            Some(
                "    from both\n    select id\n\ntable both:\n    union all one, one\n\ntable one:\n    from orders\n    select id, amount\n",
            ),
            &[&["id"]],
        ),
    ];
    for (case, body, want) in bodies {
        let emitted = emit_with_body(case, body);
        let sql = String::from_utf8(emitted.artifact().sql.clone()).expect("UTF-8");
        let facts = facts(&emitted);
        let columns: Vec<Vec<&str>> = (facts.sources.iter())
            .map(|source| source.fields.iter().map(|f| f.column.as_str()).collect())
            .collect();
        assert_eq!(columns, want, "{sql}");
        // The order of a limit relies on the key that ends it.
        let keys: Vec<_> = facts.sources.iter().flat_map(|s| &s.unique).collect();
        let id = vec![facts.sources[0].fields.first().map_or(-1, |f| f.number)];
        let relied = if sql.contains(" LIMIT ") {
            vec![&id]
        } else {
            vec![]
        };
        assert_eq!(keys, relied, "{sql}");
        let numbers: Vec<i64> = (facts.sources.iter())
            .flat_map(|source| source.fields.iter().map(|f| f.number))
            .collect();
        assert_eq!(numbers, captured(&sql), "{sql}");
    }
}

/// A source carries the declared keys on which the statement relies, which the runtime key
/// check reads, as their fields' numbers: `customers.id` follows the five declared fields of
/// `orders`. `count()` counts the joined rows themselves, so it relies on none.
#[test]
fn execution_facts_carry_the_keys_on_which_the_statement_relies() {
    let body = "    from orders\n    inner join customers on orders.amount == customers.id\n    select n = ";
    let relied: [(&str, &[Vec<i64>]); 2] = [("count(orders.id)", &[vec![5]]), ("count()", &[])];
    for (aggregate, customers) in relied {
        let emitted = emit_with_body("twin_joined", Some(&format!("{body}{aggregate}\n")));
        let facts = facts(&emitted);
        let got: Vec<(&str, &[Vec<i64>])> = (facts.sources.iter())
            .map(|source| (source.key.as_str(), source.unique.as_slice()))
            .collect();
        assert_eq!(
            got,
            [("orders", &[][..]), ("customers", customers)],
            "{aggregate}"
        );
    }
}
