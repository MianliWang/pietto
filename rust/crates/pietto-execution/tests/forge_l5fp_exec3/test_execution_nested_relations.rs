//! `tests/test_execution_nested_relations.py` (base `c32efdd`): the public `load_bundle` half of
//! the unbound Unnest test. The description half (decode, verify, `load_compiled`) is
//! `pietto-exec/tests/forge_l5fp_exec3/test_execution_nested_relations.rs`.

use pietto_execution::execution::_query::{export_bundle, load_bundle};
use pietto_execution::py::{Instance, Value};
use pietto_project_base::_project::project_compiled_schema::{
    Address, Record, Value as V, content_pin, decode, encode,
};

use super::{compile, project, refusal, s, supported};

/// `_unnest(records, position)` over the description's records.
fn unnest(records: &[&Record], position: i64) -> Record {
    let find = |kind: &str, test: &dyn Fn(&Record) -> bool| -> Address {
        let found: Vec<&&Record> = (records.iter())
            .filter(|r| r.address.kind == kind && test(r))
            .collect();
        assert_eq!(found.len(), 1, "one {kind}");
        found[0].address.clone()
    };
    let owner = find("declaration", &|r| r.get("label") == Ok(&V::str("result")));
    let source = find("port", &|r| {
        r.get("owner") == Ok(&V::Address(Address::new("source", 0)))
            && r.get("ordinal") == Ok(&V::Int(0))
    });
    Record {
        address: Address::new("unnest", position),
        values: vec![
            V::Address(owner),
            V::Int(0),
            V::Address(source),
            V::Tuple(vec![]),
            V::Tuple(vec![]),
            V::Tuple(vec![
                V::None,
                V::Tuple(vec![]),
                V::str("u0"),
                V::Bool(false),
                V::None,
            ]),
        ],
    }
}

/// tests/test_execution_nested_relations.py::test_an_unbound_unnest_record_decodes_and_is_refused
///
/// The public half: `execution.load_bundle` of each forged, re-pinned payload refuses with
/// `PIE-R1008`, the loader's category as its detail, and no attempt or outcome.
#[test]
fn test_an_unbound_unnest_record_decodes_and_is_refused() {
    let root = project("nested/postgres");
    let compiled = compile(&root, "query", "result", "postgres");
    let bundle = export_bundle(&Value::Object(Instance::CompiledQuery(compiled)))
        .unwrap_or_else(|_| panic!("export_bundle"));
    let description = decode(&bundle.payload).expect("decodes");
    let records: Vec<&Record> = description.records().collect();
    for (member, first) in [
        ("structure", true),
        ("structure", false),
        ("outputs", false),
    ] {
        for count in [1, 2] {
            let added: Vec<Record> = (0..count).map(|i| unnest(&records, i)).collect();
            let mut forged = description.clone();
            for (name, group) in &mut forged.members {
                if name == member {
                    if first {
                        let mut items = added.clone();
                        items.append(group);
                        *group = items;
                    } else {
                        group.extend(added.iter().cloned());
                    }
                }
            }
            let raw = encode(&forged).expect("encodes");
            let pin = content_pin(&raw).expect("pin");
            let category = if member == "outputs" {
                "COMPILED_RECORD_ORDER"
            } else {
                "COMPILED_UNNEST"
            };
            let (code, detail, rejected) = refusal(load_bundle(
                &Value::Bytes(raw),
                &s(&pin),
                &s(&bundle.producer),
                &s(&bundle.compatibility),
                &supported(),
            ));
            assert_eq!(code, "PIE-R1008", "{member} {count}");
            assert!(
                detail.as_deref().is_some_and(|d| d.starts_with(category)),
                "{member} {count}: {detail:?}"
            );
            assert!(rejected.attempt.is_none() && rejected.outcome.is_none());
        }
    }
}
