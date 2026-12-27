//! Differential test of the compiled IR (`build_compiled_query_block_ir`, py
//! `project_query_block_ir.py:5301`, and `verify_compiled_property_laws`, py
//! `project_query_block_ir_verification.py:5410`) against the oracle.
//!
//! `tests/fixtures/compiled_ir.jsonl` (`tools/qbir/dump_compiled_ir.py --every 5 --max-bytes
//! 40000`) holds golden compiled payloads with the declarations and scalar facts the oracle's
//! `derive_compiled_semantics(root, ())` gave (not ported yet, so the test rebuilds them from
//! the dump), and per operator the rendered IR line. `tests/fixtures/compiled_ir_where_fixed.jsonl`
//! adds seven programs of Pietto `2bb6160e`'s tests whose WHERE or HAVING fixes a key
//! (`tools/rrepair4/derived_blobs.py`, then `dump_compiled_ir.py` with no `--every`): rows_fixed,
//! text_fixed, text_having_fixed, per_not_fixed, per_float_fixed, reader_null_fixed and
//! reader_fixed matches. A literal's fact holds the literal's own value, as the unbound template
//! derives it. `PIETTO_QBIR_COMPILED_VECTORS=<file>` runs a full dump instead.

use std::sync::Arc;

use pietto_project_base::_project::project_compiled_schema::{
    Address, Description, ScalarValue, SchemaError, Value as RecordValue, unit_position,
};
use pietto_project_base::_project::recorded_payload::decode;
use pietto_project_core::_project::model::CompiledProjectInput;
use pietto_project_core::_project::module_attribution::CompiledDeclarationOccurrence;
use pietto_project_core::_project::project_completed_semantics::{
    CompiledCompletedSemanticResult, CompiledScalarFact,
};
use pietto_project_core::_project::project_grain::{
    CompiledGrainFactorIdentity, ProjectGrainFactorIdentity,
};
use pietto_project_core::_project::project_ir_relational_properties::{
    ProjectIRFactProvenance as M, ProjectIROutputValueClass,
};
use pietto_project_core::moved::_project::project_query_block_ir::CompiledIRReference;
use pietto_project_core::ports::DescriptionCheck;
use pietto_project_core::ports::{DecimalValue, PyValue};
use pietto_qbir::_project::project_query_block_ir::{
    CompiledIROperator, build_compiled_query_block_ir,
};
use pietto_qbir::_project::project_query_block_ir_verification::verify_compiled_property_laws;
use pietto_semantic::semantic::model::{
    EffectiveNullability, ResolvedType, TypeKind, ValueType, ValueTypeKind,
};
use pyvalue::PyStr;
use pyvalue::json::{Key, Value};
use pyvalue::json_read::{Hooks, loads};

/// The description was verified by the oracle's loader; the check is not under test here.
struct Accepted;
impl DescriptionCheck for Accepted {
    fn verify_description(&self, _: &Description) -> Result<(), SchemaError> {
        Ok(())
    }
}

fn get<'v>(value: &'v Value, name: &str) -> Option<&'v Value> {
    let Value::Object(pairs) = value else {
        panic!("object")
    };
    pairs
        .iter()
        .find(|(key, _)| matches!(key, Key::Str(k) if k.as_str() == Some(name)))
        .map(|(_, v)| v)
}

fn text(value: &Value) -> String {
    let Value::Str(s) = value else { panic!("str") };
    s.as_str().expect("utf-8").to_owned()
}

fn int(value: &Value) -> i64 {
    let Value::Int(n) = value else { panic!("int") };
    n.decimal_unlimited().parse().expect("i64")
}

fn array(value: &Value) -> &[Value] {
    let Value::Array(items) = value else {
        panic!("array")
    };
    items
}

fn failure(error: &SchemaError) -> String {
    match error {
        SchemaError::Compiled(error) => format!("CompiledError:{}", error.0),
        SchemaError::Python(name) | SchemaError::Raised(name, _) => (*name).to_owned(),
    }
}

/// `value()` of `dump_compiled_ir.py`.
fn value(item: &RecordValue) -> String {
    match item {
        RecordValue::None => "None".to_owned(),
        RecordValue::Bool(flag) => if *flag { "True" } else { "False" }.to_owned(),
        RecordValue::Int(number) => number.to_string(),
        RecordValue::Str(text) => format!("'{text}'"),
        RecordValue::Path(text) => format!("'{}'", text.as_str().unwrap()),
        RecordValue::Address(address) => format!("{}:{}", address.kind, address.position),
        RecordValue::Tuple(items) => {
            format!(
                "({})",
                items.iter().map(value).collect::<Vec<_>>().join(",")
            )
        }
        RecordValue::Scalar(_) => "S".to_owned(),
    }
}

fn reference(item: &CompiledIRReference) -> String {
    format!("{}:{}", item.kind, item.position)
}

/// `factor()` of `dump_compiled_ir.py`.
fn factor(identity: &ProjectGrainFactorIdentity) -> String {
    let ProjectGrainFactorIdentity::CompiledGrainFactorIdentity(identity) = identity else {
        panic!("compiled IR holds compiled factors only")
    };
    compiled_factor(identity)
}

fn compiled_factor(identity: &CompiledGrainFactorIdentity) -> String {
    let mut text = format!("{}@{}", identity.kind.value(), reference(&identity.r#ref));
    if let Some(base) = &identity.base {
        text += &format!("<{}", compiled_factor(base));
    }
    if let Some(introduction) = &identity.introduction_use {
        text += &format!("^{}", reference(introduction));
    }
    if !identity.nulling_joins.is_empty() {
        let joins: Vec<_> = identity
            .nulling_joins
            .iter()
            .map(|r| reference(r))
            .collect();
        text += &format!("!{}", joins.join("."));
    }
    if let Some(source) = &identity.source_factor {
        text += &format!("~{}", compiled_factor(source));
    }
    text
}

fn factors(items: &[ProjectGrainFactorIdentity]) -> String {
    items.iter().map(factor).collect::<Vec<_>>().join(",")
}

/// `operator_line()` of `dump_compiled_ir.py`.
fn operator_line(operator: &CompiledIROperator) -> String {
    let props = &operator.properties;
    let relational = &props.relational;
    let positions = |classes: &[Arc<ProjectIROutputValueClass>]| {
        classes
            .iter()
            .map(|class| {
                relational
                    .value_classes
                    .iter()
                    .position(|c| Arc::ptr_eq(c, class))
                    .expect("own class")
                    .to_string()
            })
            .collect::<Vec<_>>()
            .join(".")
    };
    let grain = &relational.grain;
    [
        format!("{}#{}", operator.kind, operator.r#ref.position),
        format!(
            "in={}",
            operator
                .inputs
                .iter()
                .map(|r| reference(r))
                .collect::<Vec<_>>()
                .join(",")
        ),
        format!(
            "owner={}:{}",
            operator.owner.address.kind, operator.owner.address.position
        ),
        format!(
            "fields={}",
            operator
                .fields
                .iter()
                .map(|f| format!(
                    "{}/{}/{}/{}",
                    f.evidence.name,
                    f.evidence.resolved_type.name,
                    f.evidence.resolved_type.kind.value(),
                    f.evidence.nullability.value()
                ))
                .collect::<Vec<_>>()
                .join(",")
        ),
        format!("order={}", value(&props.ordering.value)),
        format!(
            "card={}",
            props
                .cardinality
                .as_ref()
                .map_or("-".to_owned(), |c| value(&c.value))
        ),
        format!(
            "classes={}",
            relational
                .value_classes
                .iter()
                .map(|c| c
                    .members
                    .iter()
                    .map(|m| m.field_position.to_string())
                    .collect::<Vec<_>>()
                    .join("."))
                .collect::<Vec<_>>()
                .join(";")
        ),
        format!(
            "keys={}",
            relational
                .keys
                .iter()
                .map(|k| format!("{}/{}", positions(&k.determinants), k.strength.value()))
                .collect::<Vec<_>>()
                .join(";")
        ),
        format!(
            "fds={}",
            relational
                .fds
                .iter()
                .map(|f| format!(
                    "{}>{}/{}",
                    positions(&f.determinants),
                    positions(&f.dependents),
                    f.strength.value()
                ))
                .collect::<Vec<_>>()
                .join(";")
        ),
        format!("grain={}", grain.state.value()),
        format!(
            "factors={}",
            grain
                .factors
                .iter()
                .map(|f| factor(&f.identity))
                .collect::<Vec<_>>()
                .join(";")
        ),
        format!(
            "active={}",
            grain
                .active
                .iter()
                .map(factor)
                .collect::<Vec<_>>()
                .join(";")
        ),
        format!(
            "deps={}",
            grain
                .dependencies
                .iter()
                .map(|d| format!("{}>{}", factors(&d.determinants), factors(&d.dependents)))
                .collect::<Vec<_>>()
                .join(";")
        ),
    ]
    .join("|")
}

fn nullability(text: &str) -> EffectiveNullability {
    match text {
        "non_null" => EffectiveNullability::NonNull,
        "nullable" => EffectiveNullability::Nullable,
        _ => EffectiveNullability::Unknown,
    }
}

/// The completed semantics the oracle derived, rebuilt over a freshly loaded root.
fn completed(record: &Value) -> Arc<CompiledCompletedSemanticResult> {
    let raw = text(get(record, "payload").expect("payload"));
    let (description, _) =
        decode(crate::recorded_orders::placed(&raw).as_bytes()).expect("golden payload decodes");
    // The unbound template's fact of a literal holds the literal's own value.
    let literals: std::collections::HashMap<Address, PyValue> = description
        .records()
        .filter(|record| record.address.kind == "literal")
        .filter_map(|record| match record.get("value") {
            Ok(RecordValue::Scalar(scalar)) => Some((
                record.address.clone(),
                match &scalar.value {
                    ScalarValue::Bool(flag) => PyValue::Bool(*flag),
                    ScalarValue::Int(number) => PyValue::Int(pyvalue::PyInt::from(*number)),
                    ScalarValue::Float(number) => PyValue::Float(*number),
                    ScalarValue::Decimal(number) => {
                        PyValue::Decimal(DecimalValue::Finite(number.clone()))
                    }
                    ScalarValue::Str(text) => PyValue::Str(PyStr::from(text.as_str())),
                },
            )),
            _ => None,
        })
        .collect();
    let root = CompiledProjectInput::new(Arc::new(description), Arc::new(Accepted)).expect("root");
    let declarations = array(get(record, "declarations").expect("declarations"))
        .iter()
        .map(|item| {
            let item = array(item);
            Arc::new(CompiledDeclarationOccurrence {
                root: root.clone(),
                address: Arc::new(Address::new(&text(&item[0]), int(&item[1]))),
                module_path: text(&item[2]).into(),
                module_position: int(&item[3]),
                declaration_position: int(&item[4]),
                namespace: text(&item[5]),
                kind: text(&item[6]),
                name: text(&item[7]),
                let_position: match &item[8] {
                    Value::Null => None,
                    other => Some(int(other)),
                },
            })
        })
        .collect();
    let facts = array(get(record, "facts").expect("facts"))
        .iter()
        .map(|item| {
            let item = array(item);
            let address = Address::new(&text(&item[0]), int(&item[1]));
            Arc::new(CompiledScalarFact {
                root: root.clone(),
                value: literals.get(&address).cloned().unwrap_or_default(),
                address: Arc::new(address),
                value_type: Arc::new(ValueType {
                    resolved_type: Arc::new(ResolvedType {
                        name: text(&item[2]),
                        kind: TypeKind::Builtin,
                        definition: None,
                    }),
                    nullability: nullability(&text(&item[3])),
                    kind: ValueTypeKind::Known,
                    digits: Default::default(),
                }),
                operator: None,
                operands: Vec::new(),
                realization: None,
                origin: String::new(),
                parameters: None,
                introduction: None,
                nulling: Vec::new(),
                nested: None,
            })
        })
        .collect();
    Arc::new(CompiledCompletedSemanticResult {
        root,
        values: Vec::new(),
        declarations,
        facts,
        retention: Vec::new(),
        single_match_requests: Vec::new(),
        parameters: None,
    })
}

/// The oracle text has no proof markers. Check the corresponding typed claims
/// on the very same operators, including source FDs and non-inline LIMITs.
fn check_provenance(operator: &CompiledIROperator) {
    let properties = &operator.properties.relational;
    let record = &operator.record;
    if operator.kind == "source" {
        assert!(properties.keys.iter().all(|k| k.provenance == M::Unknown));
        assert!(properties.fds.iter().all(|fd| fd.provenance == M::Unknown));
    }
    if operator.kind != "result" {
        return;
    }
    if matches!(record.get("distinct"), Ok(RecordValue::Bool(true))) {
        for key in &properties.keys {
            if key.determinants.len() == properties.value_classes.len()
                && !key.determinants.is_empty()
            {
                assert_eq!(key.provenance, M::EveryState);
            }
        }
    }
    if matches!(record.get("limit"), Ok(RecordValue::Int(0 | 1)))
        && !unit_position(record).expect("valid layout").is_none()
    {
        assert!(
            properties
                .keys
                .iter()
                .any(|k| k.determinants.is_empty() && k.provenance == M::EveryState)
        );
    }
}

#[test]
fn compiled_ir_matches_the_oracle() {
    let fixture = match std::env::var("PIETTO_QBIR_COMPILED_VECTORS") {
        Ok(path) => std::fs::read_to_string(path).expect("vectors"),
        Err(_) => [
            include_str!("fixtures/compiled_ir.jsonl"),
            include_str!("fixtures/compiled_ir_where_fixed.jsonl"),
        ]
        .concat(),
    };
    let (mut checked, mut skipped, mut mismatched) = (0, 0, Vec::new());
    for (index, line) in fixture.lines().enumerate() {
        let record = loads(&PyStr::from(line), &mut Hooks::default()).expect("fixture line");
        if get(&record, "skip").is_some() {
            skipped += 1;
            continue;
        }
        let completed = completed(&record);
        let expected_build = text(get(&record, "build").expect("build"));
        let ir = match build_compiled_query_block_ir(&completed) {
            Ok(ir) => ir,
            Err(error) => {
                if failure(&error) != expected_build {
                    mismatched.push(format!(
                        "{index}: build {} != {expected_build}",
                        failure(&error)
                    ));
                }
                checked += 1;
                continue;
            }
        };
        if expected_build != "ok" {
            mismatched.push(format!("{index}: build ok != {expected_build}"));
            continue;
        }
        let expected: Vec<String> = array(get(&record, "operators").expect("operators"))
            .iter()
            .map(text)
            .collect();
        for operator in &ir.operators {
            check_provenance(operator);
        }
        // 0.2.3 left the place of None in an order to the target.
        let unplaced = |line: String| line.replace(",'last')", ")").replace(",'first')", ")");
        let actual: Vec<String> = (ir.operators.iter())
            .map(|o| unplaced(operator_line(o)))
            .collect();
        if actual != expected {
            let first = actual
                .iter()
                .zip(&expected)
                .find(|(a, b)| a != b)
                .map(|(a, b)| format!("\n  rust:   {a}\n  oracle: {b}"))
                .unwrap_or_else(|| format!(" ({} vs {} operators)", actual.len(), expected.len()));
            mismatched.push(format!("{index}: operators{first}"));
        }
        if reference(&ir.selected.r#ref) != text(get(&record, "selected").expect("selected")) {
            mismatched.push(format!("{index}: selected"));
        }
        let laws = match verify_compiled_property_laws(&ir) {
            Ok(()) => "ok".to_owned(),
            Err(error) => failure(&error),
        };
        let expected_laws = text(get(&record, "laws").expect("laws"));
        if laws != expected_laws {
            mismatched.push(format!("{index}: laws {laws} != {expected_laws}"));
        }
        checked += 1;
    }
    assert!(checked > 0, "no cells");
    assert!(
        mismatched.is_empty(),
        "{} of {checked} cells differ ({skipped} skipped):\n{}",
        mismatched.len(),
        mismatched.join("\n")
    );
}
