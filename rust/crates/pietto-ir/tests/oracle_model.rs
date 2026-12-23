//! Every oracle ScriptIR of the dump (`tools/irsql/ir_dump.py`) passes the Rust twins of the
//! IR dataclass validators (`__post_init__`): Python built each object through them. The dump is
//! `IRSQL_DUMP`, or else the subset `tests/fixtures/ir.jsonl` (`tools/l2tests/pick_subsets.py`).
#![forbid(clippy::disallowed_types, clippy::disallowed_methods)]

use pietto_ir::ir::model::{DefinitionIR, ExpressionIR, NamedWindowLocalSpecIR, WindowSpecIR};
use pietto_ir::oracle_codec::{dec_ScriptIR, get, lookup, parse, s_ref};

fn dump_path() -> std::path::PathBuf {
    std::env::var_os("IRSQL_DUMP").map_or_else(
        || std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/ir.jsonl"),
        std::path::PathBuf::from,
    )
}

type Checked = Result<(), pyvalue::PyError>;

fn local_spec(local: &NamedWindowLocalSpecIR) -> Checked {
    local.__post_init__()?;
    local
        .order_by
        .iter()
        .try_for_each(|item| item.__post_init__())?;
    local
        .frame
        .as_ref()
        .map_or(Ok(()), |frame| frame_checks(frame))
}

fn frame_checks(frame: &pietto_ir::ir::model::WindowFrameIR) -> Checked {
    frame.start.__post_init__()?;
    frame.end.__post_init__()?;
    frame.__post_init__()
}

fn spec(spec: &WindowSpecIR) -> Checked {
    spec.__post_init__()?;
    spec.order_by
        .iter()
        .try_for_each(|item| item.__post_init__())?;
    spec.frame
        .as_ref()
        .map_or(Ok(()), |frame| frame_checks(frame))
}

fn named_use(named: &pietto_ir::ir::model::NamedWindowUseIR) -> Checked {
    named.occurrence.owner.__post_init__()?;
    named.occurrence.__post_init__()?;
    named.target.owner.__post_init__()?;
    named.target.__post_init__()?;
    local_spec(&named.local_spec)?;
    named.__post_init__()
}

/// The validators of `expression` and everything under it; the count of nodes checked.
fn expression(expression: &ExpressionIR, checked: &mut usize) -> Checked {
    *checked += 1;
    match expression {
        ExpressionIR::AnyFieldIR(node) => node.__post_init__()?,
        ExpressionIR::ExistsIR(node) => node.__post_init__()?,
        ExpressionIR::WindowCallIR(node) => {
            node.identity.__post_init__()?;
            spec(&node.spec)?;
            node.named_use.as_deref().map_or(Ok(()), named_use)?;
            node.__post_init__()?;
        }
        ExpressionIR::AggregateWindowCallIR(node) => {
            spec(&node.spec)?;
            node.named_use.as_deref().map_or(Ok(()), named_use)?;
            node.__post_init__()?;
        }
        _ => {}
    }
    expression
        .nested_expressions()
        .into_iter()
        .try_for_each(|nested| self::expression(nested, checked))
}

#[test]
fn oracle_ir_passes_the_validators() {
    let path = dump_path();
    let (mut scripts, mut checked) = (0, 0);
    for line in std::fs::read_to_string(path).unwrap().lines() {
        let record = parse(line);
        let Some(ir) = lookup(&record, "ir").filter(|ir| !matches!(ir, pyvalue::json::Value::Null))
        else {
            continue;
        };
        scripts += 1;
        let id = s_ref(get(&record, "id"));
        for definition in &dec_ScriptIR(ir).definitions {
            let DefinitionIR::RelationIR(relation) = definition else {
                continue;
            };
            for declaration in &relation.named_windows {
                declaration.occurrence.owner.__post_init__().unwrap();
                declaration.occurrence.__post_init__().unwrap();
                if let Some(base) = &declaration.base {
                    base.target.__post_init__().unwrap();
                    base.__post_init__().unwrap();
                }
                local_spec(&declaration.local_spec).unwrap();
                declaration
                    .__post_init__()
                    .unwrap_or_else(|error| panic!("{id}: {error:?}"));
            }
            for (_, expressions) in relation.field_expressions() {
                for item in &expressions {
                    expression(item, &mut checked)
                        .unwrap_or_else(|error| panic!("{id}: {error:?}"));
                }
            }
            relation
                .__post_init__()
                .unwrap_or_else(|error| panic!("{id}: {error:?}"));
        }
    }
    eprintln!("validators: {scripts} scripts, {checked} expression nodes, all pass");
    assert!(scripts > 0);
}

/// Each validator's ValueError text, as Python raises it.
#[test]
fn validators_reject_with_python_messages() {
    use pietto_ir::ir::model::{
        WindowFrameBoundIR, WindowFrameBoundKindIR, WindowFrameExclusionIR, WindowFrameIR,
        WindowFrameUnitIR, WindowFunctionIdentityIR, WindowFunctionRoleIR,
    };
    use std::sync::Arc;
    let message = |result: Checked| result.unwrap_err().message;
    let identity = |namespace: Vec<&str>, name: &str| WindowFunctionIdentityIR {
        namespace: namespace.into_iter().map(str::to_owned).collect(),
        name: name.to_owned(),
        role: WindowFunctionRoleIR::WindowFunction,
    };
    assert_eq!(
        message(identity(vec![""], "rank").__post_init__()),
        "namespace components must be non-empty"
    );
    assert_eq!(
        message(identity(vec![], "").__post_init__()),
        "name must be non-empty"
    );
    let bound = |kind| Arc::new(WindowFrameBoundIR { kind, offset: None });
    assert_eq!(
        message(bound(WindowFrameBoundKindIR::OffsetPreceding).__post_init__()),
        "offset frame bounds require expression IR"
    );
    let frame = WindowFrameIR {
        unit: WindowFrameUnitIR::Rows,
        start: bound(WindowFrameBoundKindIR::UnboundedPreceding),
        end: bound(WindowFrameBoundKindIR::CurrentRow),
        exclusion: WindowFrameExclusionIR::NoOthers,
        frame_is_explicit: false,
        end_is_explicit: false,
        exclusion_is_explicit: false,
    };
    assert_eq!(
        message(frame.__post_init__()),
        "default frame IR must retain Pietto effective defaults"
    );
    let shorthand = WindowFrameIR {
        frame_is_explicit: true,
        end: bound(WindowFrameBoundKindIR::UnboundedFollowing),
        ..frame
    };
    assert_eq!(
        message(shorthand.__post_init__()),
        "shorthand frame IR requires an effective CURRENT ROW end"
    );
}

/// A number written with a dot keeps its digits, and equals and hashes as its binary64.
#[test]
fn a_written_number_equals_its_binary64() {
    use pietto_ir::ir::model::StaticValue;
    use std::hash::{BuildHasher, BuildHasherDefault, DefaultHasher};

    let written = |digits: &str| {
        StaticValue::Decimal(pyvalue::decimal::PyDecimal::from_literal(digits).expect("digits"))
    };
    let hash = |value: &StaticValue| BuildHasherDefault::<DefaultHasher>::default().hash_one(value);
    for (left, right) in [
        (written("0.10"), written("0.1")),
        (written("0.10"), StaticValue::Float(0.1)),
        (written("2.0"), StaticValue::Int(2)),
        (written("0.1000000000000000055"), StaticValue::Float(0.1)),
    ] {
        assert_eq!(left, right);
        assert_eq!(hash(&left), hash(&right), "{left:?}");
    }
    assert_ne!(written("0.10"), written("0.11"));
}
