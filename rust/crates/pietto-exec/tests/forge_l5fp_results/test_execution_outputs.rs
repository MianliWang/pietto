//! `tests/test_execution_outputs.py` (base `c32efdd`): a general output's columns, units and
//! original realizations cannot be replaced by a matching shape; the PostgreSQL carrier of a
//! collected field is decoded strictly and its child rows are charged per execution.

use std::path::PathBuf;
use std::sync::Arc;

use pietto_emit::_project::project_sql_emission::{EmissionArtifact, EmissionArtifactBase};
use pietto_emit::_project::project_sql_emission_aggregation::AggregateProjectionColumn;
use pietto_emit::_project::project_sql_emission_ast::{
    RowBody, RowColumn, RowValueColumn, SQLJoinQuery, SQLRowQuery, Unit, build_row_requirements,
    query_units, row_parameter_leaves,
};
use pietto_emit::_project::project_sql_emission_cli::{_emit_owner, _prepare_emission_context};
use pietto_emit::_project::project_sql_emission_inspection::{
    InspectionArtifact, InspectionColumn,
};
use pietto_emit::_project::project_sql_emission_rendering::{render_join_sql, render_row_sql};
use pietto_emit::_project::project_sql_emission_rows::{Realization, StageColumn};
use pietto_emit::_project::project_sql_emission_sets::{SetBody, SetColumn};
use pietto_emit::py::{
    EmissionOutcomeOrDuckDBEmissionOrSQLiteEmission as Outcome, SQLRowQueryOrCompiledSQLQuery as R,
    SQLSelectOrSQLRowQueryOrSQLJoinQuery as Q,
};
use pietto_exec::_project::project_execution::{ExecutionLimits, prepare_bound_execution};
use pietto_exec::_project::project_execution_reader::{
    ExecutionPayloads, NativeMeta, PgColumnMeta, bind_postgres_output, decode_carrier_rows,
};
use pietto_exec::_project::project_execution_template::{ExecutionBinding, prepare_template};
use pietto_exec::py::EmissionArtifactOrCompiledEmissionArtifact as Artifact;
use pietto_plan::_project::project_sql_plan_literals::ProjectSQLLiteralPolicy;
use pietto_project_core::_project::model::ProjectRowFieldNullability;
use pietto_project_core::py::BoolOrStr;
use pietto_results::_project::project_arrow_result::{_value, Value, bind_arrow};
use pietto_results::_project::project_result_binding::{
    Bound, Observed, ProducerNestedBinding, ProducerResultBinding, bind_producer,
};
use pietto_results::_project::project_result_output::{
    Column, GeneralOutput, OutputColumn, OutputUnit, Upward, prepare_output, verify_output,
};
use pyvalue::json::{Key, Value as Json};
use pyvalue::{PyInt, PyStr};

use crate::forge::{
    artifact, bind, drop_last, emission, pg_access, prepare_bound, reversed, template,
};

/// `_pietto_execution_rows_cases.build(directory, "postgres", case, variant)`: the corpus project
/// of the case (`stage2/prep/l5fp-results/dump_cases.py` checked that its source and contract are
/// the fixture's), emitted for the `result` owner under the fixture's policy.
fn build(case: &str) -> Artifact {
    let policy = if case == "T_row_direct/query_bind" {
        ProjectSQLLiteralPolicy::BindSafeLiterals
    } else {
        ProjectSQLLiteralPolicy::PreserveLiterals
    };
    let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("tests/fixtures/corpus/project")
        .join(case)
        .join("postgres");
    let Ok(context) = _prepare_emission_context(&dir, &"contract.json".into()) else {
        panic!("{case}: no emission context")
    };
    let owner = (context.owners.iter())
        .find(|o| o.identity.declared_name == "result")
        .expect("a result owner");
    let Outcome::EmissionOutcome(outcome) = _emit_owner(&context, owner, "postgres", policy, false)
    else {
        panic!("{case}: not an emission outcome")
    };
    assert_eq!(outcome.status, "VERIFIED", "{case}");
    Artifact::EmissionArtifact(outcome.artifact.clone().expect("verified"))
}

/// `prepare_output(artifact)`.
fn output(artifact: &Artifact) -> Arc<GeneralOutput> {
    prepare_output(&artifact.held(), None).expect("output")
}

/// One item of `tests/fixtures/forge_l5fp_results.json` (`stage2/prep/l5fp-results/
/// dump_fixtures.py` under the 0.2.3 oracle over the base tree's helpers).
fn fixture(name: &str) -> Json {
    let all = pyvalue::json_read::loads(
        &PyStr::from(include_str!("../fixtures/forge_l5fp_results.json")),
        &mut Default::default(),
    )
    .expect("fixture JSON");
    get(&all, name).clone()
}

fn get<'a>(value: &'a Json, name: &str) -> &'a Json {
    let Json::Object(pairs) = value else {
        panic!("not an object")
    };
    &(pairs.iter())
        .find(|(k, _)| *k == Key::Str(PyStr::from(name)))
        .unwrap_or_else(|| panic!("{name}"))
        .1
}

fn text(value: &Json) -> String {
    let Json::Str(text) = value else {
        panic!("not a string")
    };
    text.as_str().expect("UTF-8").to_owned()
}

fn number(value: &Json) -> i64 {
    let Json::Int(n) = value else {
        panic!("not an int")
    };
    n.decimal_unlimited().parse().expect("i64")
}

/// A psycopg `Column(name, type_code, null_ok=None)`.
fn pg_column(name: &str, type_code: i64) -> NativeMeta {
    NativeMeta::Postgres(PgColumnMeta {
        name: name.to_owned(),
        type_code,
        null_ok: None,
        precision: None,
        scale: None,
        display_size: None,
        internal_size: None,
    })
}

/// `dataclasses.replace(output)`: a field-for-field copy (the output is not `Clone`).
fn copy_output(o: &GeneralOutput) -> GeneralOutput {
    GeneralOutput {
        artifact: o.artifact.clone(),
        contract: o.contract.clone(),
        binding: o.binding.clone(),
        units: o.units.clone(),
        columns: o.columns.clone(),
        guarded: o.guarded.clone(),
    }
}

/// `dataclasses.replace(column)`.
fn copy_column(c: &OutputColumn) -> OutputColumn {
    OutputColumn {
        original: c.original.clone(),
        field: c.field.clone(),
        ordinal: c.ordinal,
        label: c.label.clone(),
        export: c.export.clone(),
        terminal: c.terminal.clone(),
        realization: c.realization.clone(),
        source_field: c.source_field.clone(),
    }
}

fn scalar(column: &Column) -> &Arc<OutputColumn> {
    match column {
        Column::Output(column) => column,
        Column::Nested(_) => panic!("a collected column"),
    }
}

fn int(value: i64) -> Value {
    Value::Int(PyInt::from(value))
}

fn s(value: &str) -> Value {
    Value::Str(PyStr::from(value))
}

fn list(items: impl IntoIterator<Item = Value>) -> Value {
    Value::List(items.into_iter().collect())
}

fn tuple(items: impl IntoIterator<Item = Value>) -> Value {
    Value::Tuple(items.into_iter().collect())
}

/// tests/test_execution_outputs.py::test_outer_join_and_set_have_result_authority
#[test]
fn test_outer_join_and_set_have_result_authority() {
    let outer = output(&build("W_join_values/left_marker"));
    let nullable = scalar(&outer.columns[1]);
    assert!(
        nullable
            .realization
            .as_ref()
            .expect("realization")
            .nullable_true()
    );
    assert!(nullable.source_field.is_some());
    let selected = output(&build("S_set_forms/union_all"));
    let first = scalar(&selected.columns[0]);
    assert!(first.source_field.is_none());
    let InspectionColumn::Set(set) = &first.original else {
        panic!("a set column")
    };
    assert_eq!(set.inputs.len(), 2);
    let forged = GeneralOutput {
        units: selected.units.clone(),
        ..copy_output(&outer)
    };
    assert_py_err!(
        verify_output(&forged, &outer.artifact, &outer.contract, None),
        ["ResultError"],
        "^OUTPUT_INVENTORY$"
    );
}

/// `nested.real(probe, directory)`: the rows reader's binding of a real Collect output (`renamed`,
/// then `c(i, b, t)`), bound with `metadata(output)`'s description.
fn collect_producer() -> Arc<ProducerResultBinding> {
    let item = fixture("collect");
    let outcome = emission(
        &text(get(&item, "source")),
        &text(get(&item, "contract")),
        ProjectSQLLiteralPolicy::PreserveLiterals,
    );
    assert_eq!(outcome.status, "VERIFIED", "{:?}", outcome.diagnostics);
    let output = output(&artifact(&outcome));
    let Json::Array(columns) = get(&item, "description") else {
        panic!("description")
    };
    let description: Vec<NativeMeta> = (columns.iter())
        .map(|c| {
            let Json::Array(pair) = c else { panic!("pair") };
            pg_column(&text(&pair[0]), number(&pair[1]))
        })
        .collect();
    bind_postgres_output(&output, Some(&description)).expect("the rows reader's binding")
}

/// tests/test_execution_outputs.py::test_an_absent_container_has_only_null_arrays
///
/// S16's NULLABLE container: the count and every array are NULL together.
#[test]
fn test_an_absent_container_has_only_null_arrays() {
    let producer = collect_producer();
    let Bound::Nested(bound) = &producer.fields[1] else {
        panic!("a collected field")
    };
    let optional = ProducerResultBinding {
        contract: producer.contract.clone(),
        artifact: producer.artifact.clone(),
        fields: vec![
            producer.fields[0].clone(),
            Bound::Nested(Arc::new(ProducerNestedBinding {
                field: bound.field.clone(),
                column: bound.column.clone(),
                count: bound.count.clone(),
                children: bound.children.clone(),
                nullable: true,
            })),
        ],
        projection: producer.projection.clone(),
        output: producer.output.clone(),
    };
    let row = |count: Value, i: Value| tuple([int(7), count, i, Value::None, Value::None]);
    let (decoded, children) =
        decode_carrier_rows(&optional, &[row(Value::None, Value::None)], 0).expect("decoded");
    assert_eq!(
        format!("{:?}", (decoded, children)),
        format!("{:?}", (vec![vec![int(7), Value::None]], 0))
    );
    assert_py_err!(
        decode_carrier_rows(&optional, &[row(Value::None, list([int(7)]))], 1),
        ["ResultError"],
        "^EXECUTION_CARRIER$"
    );
}

/// tests/test_execution_outputs.py::test_child_rows_are_counted_per_execution_before_allocation
///
/// Python assembles the payloads with `object.__new__` and stubs `build_managed_batch`, so its
/// first chunk's 2**20 - 1 child rows allocate nothing. The real batch builder admits at most
/// 8 MiB per batch (`_base_charge`), so no real batch holds them: the first chunk is charged
/// where `accept` charges it before any allocation (`decode_carrier_rows` under the full child
/// cap), and the payloads are assembled from their fields in the state the stubbed first `accept`
/// leaves (one parent row, one batch of the stub's usage 1, 2**20 - 1 child rows) around a real
/// request, binding and batch builder. `len(built)` is `batches`.
#[test]
fn test_child_rows_are_counted_per_execution_before_allocation() {
    let producer = collect_producer();
    let cap: i64 = 1 << 20;
    let n = usize::try_from(cap - 1).expect("size");
    let first = tuple([
        int(1),
        int(cap - 1),
        list(std::iter::repeat_n(int(0), n)),
        list(std::iter::repeat_n(Value::None, n)),
        list(std::iter::repeat_n(Value::None, n)),
    ]);
    let (decoded, children) = decode_carrier_rows(&producer, &[first], cap).expect("decoded");
    assert_eq!((decoded.len(), children), (1, cap - 1));
    let request = prepare_bound(&bind(&template(), &[2]), pg_access()).expect("a request");
    let mut payloads = ExecutionPayloads {
        request,
        binding: bind_arrow(&producer, None, None, None, None, None).expect("binding"),
        producer,
        nested: true,
        rows: 1,
        batches: 1,
        bytes: 1,
        children: cap - 1,
    };
    // Parents stay the only row unit; the child rows have their own counter.
    let second = tuple([
        int(2),
        int(2),
        list([int(1), int(2)]),
        list([Value::Bool(true), Value::Bool(false)]),
        list([s("x"), s("y")]),
    ]);
    assert_py_err!(
        payloads.accept(&[second]),
        ["ResultError"],
        "^COLLECTION_RESOURCE_LIMIT$"
    );
    assert_eq!(
        (payloads.rows, payloads.children, payloads.batches),
        (1, cap - 1, 1)
    );
    let third = tuple([
        int(3),
        int(1),
        list([int(3)]),
        list([Value::Bool(false)]),
        list([s("z")]),
    ]);
    let mut batch = payloads.accept(&[third]).expect("the last child row");
    assert_eq!(
        (payloads.rows, payloads.children, payloads.batches),
        (2, cap, 2)
    );
    batch.close();
}

/// tests/test_execution_outputs.py::test_value_sensitive_fact_root_and_same_type_swap
#[test]
fn test_value_sensitive_fact_root_and_same_type_swap() {
    let item = fixture("value_sensitive");
    let outcome = emission(
        &text(get(&item, "source")),
        &text(get(&item, "contract")),
        ProjectSQLLiteralPolicy::BindSafeLiterals,
    );
    assert_eq!(outcome.status, "VERIFIED", "{:?}", outcome.diagnostics);
    let t = prepare_template(&artifact(&outcome)).expect("template");
    let (a, b) = (bind(&t, &[1]), bind(&t, &[5]));
    let upward = |binding: &Arc<ExecutionBinding>| -> Upward { binding.clone() };
    let out = prepare_output(&a.artifact.held(), Some(upward(&a))).expect("output");
    assert_py_err!(
        prepare_bound_execution(
            &b,
            pg_access(),
            Arc::new(ExecutionLimits::default()),
            "stable",
            None,
            Some(out.clone()),
            None,
            "",
            None,
            None,
        ),
        ["ValueError"],
        "^ROOT$"
    );
    let max = |o: &GeneralOutput| {
        let realization = scalar(&o.columns[0])
            .realization
            .clone()
            .expect("realization");
        format!("{:?}", realization.domain.get("max"))
    };
    assert_eq!(
        max(&out),
        format!(
            "{:?}",
            Some(pyvalue::json::Value::Str(PyStr::from("2147483648")))
        )
    );
    let other = prepare_output(&b.artifact.held(), Some(upward(&b))).expect("output");
    assert_eq!(
        max(&other),
        format!(
            "{:?}",
            Some(pyvalue::json::Value::Str(PyStr::from("2147483652")))
        )
    );
    let forged = GeneralOutput {
        columns: reversed(&out.columns),
        ..copy_output(&out)
    };
    assert_py_err!(
        verify_output(
            &forged,
            &a.artifact.held(),
            &out.contract,
            Some(&upward(&a))
        ),
        ["ValueError"],
        "^OUTPUT_COLUMNS$"
    );
}

/// A field-for-field copy of each listed struct (every field named: a new field fails to compile
/// here); `graft!(base, field = value, ...)` is `dataclasses.replace` without a check, as
/// `object.__setattr__` of a frozen object (pietto-results' forge macro).
macro_rules! graftable {
    ($($ty:path { $($field:ident),* $(,)? })*) => {$(
        impl Graft for $ty {
            fn forge_copy(&self) -> Self {
                Self { $($field: self.$field.clone()),* }
            }
        }
    )*};
}

macro_rules! graft {
    ($base:expr $(, $field:ident = $value:expr)* $(,)?) => {{
        #[allow(unused_mut)]
        let mut forged = $base.forge_copy();
        $(forged.$field = $value;)*
        Arc::new(forged)
    }};
}

trait Graft {
    fn forge_copy(&self) -> Self;
}

graftable! {
    SQLRowQuery { request, bodies, nodes }
    SQLJoinQuery { request, units, nodes }
    RowBody {
        definition, block, index, scan, columns, terminals, predicate, r#final, symbol,
        cte_columns, aggregation, window, laterals
    }
    SetBody {
        definition, body, index, kind, quantifier, operands, columns, terminals, r#final, symbol,
        cte_columns, predicate, aggregation, window
    }
    RowValueColumn {
        ordinal, export, projection, site, expression, value, symbol, label, column, link
    }
    AggregateProjectionColumn { ordinal, export, projection, input_port, read, symbol, label, column }
    SetColumn { ordinal, source, export, output, inputs, realization, symbol, label, column }
}

/// Python's in-place change of an object the output shares with its artifact's statement (a
/// realization's `domain` or `nullable`, a set column's `inputs`): Rust holds them behind `Arc`
/// without interior mutability, so the coherent change is a copy of the statement with the
/// changed node grafted into its last unit and an artifact the emitter would assemble around it
/// (`_realize_row_query`: its rendering, requirements and parameter uses re-derived from the
/// copy, so the new node identities keep the SQL ranges and requirement subjects whole), with the
/// output's own column re-pointed at the changed realization.
fn regrafted(
    output: &GeneralOutput,
    unit: Unit,
    column: Option<(usize, Arc<Realization>)>,
) -> GeneralOutput {
    let Some(base) = (match &output.artifact {
        InspectionArtifact::Project(project) => project.base(),
        InspectionArtifact::Compiled(_) => None,
    }) else {
        panic!("a project artifact")
    };
    let ast = match &base.ast {
        Q::SQLRowQuery(query) => {
            let mut bodies = query.bodies.clone();
            *bodies.last_mut().expect("a unit") = unit;
            Q::SQLRowQuery(graft!(query, bodies = bodies))
        }
        Q::SQLJoinQuery(query) => {
            let mut units = query.units.clone();
            *units.last_mut().expect("a unit") = unit;
            Q::SQLJoinQuery(graft!(query, units = units))
        }
        _ => panic!("a generated statement"),
    };
    let rendered = match &ast {
        Q::SQLJoinQuery(join) => render_join_sql(&base.arena, join),
        Q::SQLRowQuery(row) => render_row_sql(&base.arena, &R::SQLRowQuery(row.clone())),
        _ => unreachable!("a row or JOIN statement"),
    }
    .expect("rendered");
    let (original_requirements, generated_requirements) =
        build_row_requirements(&base.arena, &base.request, &ast);
    let parameter_uses = (row_parameter_leaves(query_units(&ast)).iter())
        .map(|leaf| leaf.r#use().clone())
        .collect();
    let artifact: Arc<dyn EmissionArtifact> = Arc::new(EmissionArtifactBase {
        arena: base.arena.clone(),
        request: base.request.clone(),
        ast,
        rendered,
        original_requirements,
        generated_requirements,
        fixed_values: base.fixed_values.clone(),
        parameter_uses,
    });
    let mut columns = output.columns.clone();
    if let Some((i, realization)) = column {
        let changed = OutputColumn {
            realization: Some(realization),
            ..copy_column(scalar(&columns[i]))
        };
        columns[i] = Column::Output(Arc::new(changed));
    }
    GeneralOutput {
        artifact: InspectionArtifact::Project(artifact),
        columns,
        ..copy_output(output)
    }
}

/// `realization.<field> = <changed>` on the realization of the last unit's row column `i`
/// (a value or an aggregate projection): every stage column of that row column holding it is
/// re-pointed at the changed copy.
fn realization_changed(
    output: &GeneralOutput,
    i: usize,
    change: impl FnOnce(&mut Realization),
) -> GeneralOutput {
    let old = scalar(&output.columns[i])
        .realization
        .clone()
        .expect("realization");
    let mut changed = (*old).clone();
    change(&mut changed);
    let new = Arc::new(changed);
    let moved = |stage: &Arc<StageColumn>| -> Arc<StageColumn> {
        if stage
            .realization
            .as_ref()
            .is_some_and(|r| Arc::ptr_eq(r, &old))
        {
            Arc::new(StageColumn {
                realization: Some(new.clone()),
                ..(**stage).clone()
            })
        } else {
            stage.clone()
        }
    };
    let OutputUnit::Unit(Unit::Row(body)) = output.units.last().expect("a unit") else {
        panic!("a row body")
    };
    let row = match &body.columns[i] {
        RowColumn::Value(c) => RowColumn::Value(graft!(c, column = moved(&c.column))),
        RowColumn::AggregateProjection(c) => RowColumn::AggregateProjection(graft!(
            c,
            read = moved(&c.read),
            column = moved(&c.column)
        )),
        _ => panic!("a value or aggregate projection column"),
    };
    let mut columns = body.columns.clone();
    columns[i] = row;
    let unit = Unit::Row(graft!(body, columns = columns));
    regrafted(output, unit, Some((i, new)))
}

/// tests/test_execution_outputs.py::test_computed_metadata_and_original_damage
///
/// `terminal=artifact` puts an object that is no unit in the column; Rust's `OutputUnit` holds
/// units only, so the foreign terminal is the first unit of another build of the same case.
#[test]
fn test_computed_metadata_and_original_damage() {
    let artifact = build("T_row_direct/query_bind");
    let held = artifact.held();
    let output = output(&artifact);
    let type_code = |storage: &str| match storage {
        "pg_int2" => 21,
        "pg_int4" => 23,
        "pg_int8" => 20,
        "pg_bool" => 16,
        other => panic!("{other}"),
    };
    let metadata: Vec<NativeMeta> = (output.columns.iter())
        .map(|c| {
            let c = scalar(c);
            let storage = c
                .realization
                .as_ref()
                .expect("realization")
                .storage
                .get("kind");
            let Some(Json::Str(kind)) = storage else {
                panic!("a storage kind")
            };
            pg_column(&c.label, type_code(kind.as_str().expect("UTF-8")))
        })
        .collect();
    let binding = bind_postgres_output(&output, Some(&metadata)).expect("binding");
    let Bound::Field(second) = &binding.fields[1] else {
        panic!("a scalar binding")
    };
    // The original UNKNOWN is retained, never non-null proof.
    assert!(second.nullable);
    assert_eq!(
        second.field.nullability,
        ProjectRowFieldNullability::Unknown
    );
    let leaf = second.leaf();
    let value = _value(&int(2_147_483_648), &leaf, false).expect("in the domain");
    assert_eq!(format!("{value:?}"), format!("{:?}", int(2_147_483_648)));
    for outside in [int(2_147_483_649), Value::Bool(true)] {
        assert_py_err!(
            _value(&outside, &leaf, false),
            ["ResultError"],
            "^VALUE_DOMAIN$"
        );
    }
    let observations: Vec<Observed> = (binding.fields.iter())
        .map(|f| match f {
            Bound::Field(f) => Observed::Scalar(f.observation.clone()),
            Bound::Nested(_) => panic!("a scalar binding"),
        })
        .collect();
    assert_py_err!(
        bind_producer(&output.contract, &held, &observations, None, None),
        ["ResultError"],
        "^PRODUCER_UNSUPPORTED$"
    );
    let columns = &output.columns;
    let first = scalar(&columns[0]);
    let foreign = output_of_another_build();
    let with_first = |changed: OutputColumn| {
        let mut forged = columns.clone();
        forged[0] = Column::Output(Arc::new(changed));
        forged
    };
    let mut shared = columns.clone();
    shared[1] = Column::Output(Arc::new(OutputColumn {
        source_field: first.source_field.clone(),
        ..copy_column(scalar(&columns[1]))
    }));
    let mut appended = columns.clone();
    appended.push(columns[0].clone());
    let mut rotated = vec![columns[0].clone()];
    rotated.extend_from_slice(&columns[..columns.len() - 1]);
    for (forged, code) in [
        (reversed(columns), "COLUMNS"),
        (drop_last(columns), "INVENTORY"),
        (appended, "INVENTORY"),
        (rotated, "COLUMNS"),
        (
            with_first(OutputColumn {
                source_field: None,
                ..copy_column(first)
            }),
            "REALIZATION",
        ),
        (shared, "REALIZATION"),
        (
            with_first(OutputColumn {
                terminal: foreign,
                ..copy_column(first)
            }),
            "COLUMNS",
        ),
    ] {
        let damaged = GeneralOutput {
            columns: forged,
            ..copy_output(&output)
        };
        assert_py_err!(
            verify_output(&damaged, &held, &output.contract, None),
            ["ValueError"],
            &format!("^OUTPUT_{code}$")
        );
    }
    // A coordinated native description cannot certify a corrupted original range.
    let corrupted = realization_changed(&output, 1, |r| {
        r.domain.insert(
            "max".to_owned(),
            Json::Str(PyStr::from("9223372036854775807")),
        );
    });
    assert_py_err!(
        bind_postgres_output(&Arc::new(corrupted), Some(&metadata)),
        ["ValueError"],
        "^Emission inspection requires a verified artifact: plan_ast_correspondence$"
    );
}

/// The first unit of another build of `T_row_direct/query_bind` (a foreign object).
fn output_of_another_build() -> OutputUnit {
    output(&build("T_row_direct/query_bind")).units[0].clone()
}

/// tests/test_execution_outputs.py::test_family_authority_cannot_be_replaced_by_matching_shape
///
/// Python changes objects the output shares with its artifact's statement in place (a count's
/// `domain["max"]`, an outer column's `nullable`, a set column's `inputs`); here each change is
/// grafted into a copy of the statement and the output re-rooted on it (`regrafted`): the
/// inspection re-derives the statement from the plan and refuses the matching shape.
#[test]
fn test_family_authority_cannot_be_replaced_by_matching_shape() {
    for (case, damage) in [
        ("X_aggregate_global/bag", "count"),
        ("W_join_values/left_marker", "outer"),
        ("S_set_forms/union_all", "set"),
    ] {
        let output = output(&build(case));
        let forged = match damage {
            "count" => {
                let i = (output.columns.iter())
                    .position(|c| {
                        let r = scalar(c).realization.as_ref().expect("realization");
                        format!("{:?}", r.domain.get("min"))
                            == format!("{:?}", Some(Json::Str(PyStr::from("0"))))
                    })
                    .expect("a count");
                realization_changed(&output, i, |r| {
                    r.domain
                        .insert("max".to_owned(), Json::Str(PyStr::from("10")));
                })
            }
            "outer" => realization_changed(&output, 1, |r| r.nullable = BoolOrStr::Bool(false)),
            _ => {
                let OutputUnit::Unit(Unit::Set(body)) = output.units.last().expect("a unit") else {
                    panic!("a set body")
                };
                let original = &body.columns[0];
                let column = graft!(original, inputs = reversed(&original.inputs));
                let mut columns = body.columns.clone();
                columns[0] = column;
                regrafted(&output, Unit::Set(graft!(body, columns = columns)), None)
            }
        };
        assert_py_err!(
            verify_output(&forged, &forged.artifact, &output.contract, None),
            ["ValueError"],
            "^Emission inspection requires a verified artifact: plan_ast_correspondence$"
        );
    }
}
