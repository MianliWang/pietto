//! `tests/test_results_portability.py`: the portable contract writer and the closed document
//! boundary refuse grafted roots and every limit. The `_pietto_results_correspondence` halves
//! (an independent Python checker, no Rust counterpart) are not ported.

use std::sync::Arc;

use pietto_ast::ast_nodes::Ast;
use pietto_emit::py::ProjectSQLPlanVerificationOrCompiledSQLPlanVerification as Verification;
use pietto_observe::_project::project_result_contract_pure_boundary::{
    DocumentLimits, decode_contract, limits_for,
};
use pietto_plan::_project::project_sql_plan_verification::ProjectSQLPlanVerification;
use pietto_results::_project::project_result_contract::{
    PiettoResultContract, ResultField, ResultShape, Roots, Shape, build_result_contract,
    verify_result_contract,
};
use pietto_results::_project::project_result_contract_portable::export_result_contract;

use crate::forge::{build_neutral, reversed, source, with_entry};
use crate::forge_l5fp_results::common::{build_files, descriptor_sources};

type Built = (Arc<Ast>, Verification, Arc<PiettoResultContract>);

fn contract(built: (Arc<Ast>, Arc<ProjectSQLPlanVerification>)) -> Built {
    let (ast, checked) = built;
    let verification = Verification::ProjectSQLPlanVerification(checked);
    let contract = build_result_contract(&ast, &verification, None).expect("contract");
    (ast, verification, contract)
}

/// `contract_fixture(root, "postgres")`.
fn postgres(name: &str) -> Built {
    contract(build_neutral(name, &source("postgres")))
}

/// tests/test_results_portability.py::test_document_limit_is_not_the_arrow_field_limit
#[test]
fn test_document_limit_is_not_the_arrow_field_limit() {
    let fields: String = (0..65).map(|i| format!("    value{i}: Int\n")).collect();
    let projection: String = (0..65).map(|i| format!("        value{i}\n")).collect();
    let text = format!(
        "shape Row:\n{fields}source rows: Row = postgres.table(\"rows\")\ntable result:\n    from rows\n    select:\n{projection}"
    );
    let (ast, verification, contract) = contract(build_neutral("many_fields", &text));
    let limits = DocumentLimits::default();
    let exported = export_result_contract(&ast, &contract, &verification, limits).expect("export");
    assert_eq!(exported.view.fields().expect("fields").len(), 65);
    assert!(exported.canonical_bytes().len() < limits.bytes / 4);
    let small = DocumentLimits {
        fields: 64,
        ..limits
    };
    assert_py_err!(
        export_result_contract(&ast, &contract, &verification, small),
        ResultError,
        "DOCUMENT_LIMIT"
    );
    verify_result_contract(&ast, &contract, &verification).expect("contract");
}

/// A constant's read is a literal of its declared type in the document, a date included, which no
/// source text writes.
#[test]
fn a_date_constant_is_a_literal_of_the_document() {
    let text = "earliest: Date = \"2024-01-31\"\nlatest: Timestamp = \"2024-01-31 08:30:00.25\"\n\
        type Day = Date:\n    ensure self >= earliest\n\
        type Moment = Timestamp:\n    ensure self <= latest\n\
        shape Row:\n    day: Day\n    moment: Moment\n\
        source rows: Row = postgres.table(\"rows\")\n\
        table result:\n    from rows\n    select:\n        day\n        moment\n";
    let (ast, verification, contract) = contract(build_neutral("date_constant", text));
    let exported =
        export_result_contract(&ast, &contract, &verification, DocumentLimits::default())
            .expect("export");
    let bytes = String::from_utf8_lossy(exported.canonical_bytes()).into_owned();
    for (kind, value) in [
        ("Date", "2024-01-31"),
        ("Timestamp", "2024-01-31T08:30:00.250000"),
    ] {
        assert_eq!(bytes.matches(&format!("\"kind\":\"{kind}\"")).count(), 1);
        assert_eq!(bytes.matches(&format!("\"value\":\"{value}\"")).count(), 1);
    }
    decode_contract(bytes.as_bytes(), DocumentLimits::default()).expect("decoded");
    for (written, other) in [
        ("2024-01-31\"", "2024-02-30\""),
        ("2024-01-31\"", "20240131\""),
        ("08:30:00.250000", "08:30:00.25"),
        ("08:30:00.250000", "08:30:00+00:00"),
    ] {
        assert_py_err!(
            decode_contract(
                bytes.replace(written, other).as_bytes(),
                DocumentLimits::default()
            ),
            ContractDocumentError,
            "NUMBER"
        );
    }
}

/// tests/test_results_portability.py::test_equivalent_file_construction_order_and_reference_limit
#[test]
fn test_equivalent_file_construction_order_and_reference_limit() {
    let files = descriptor_sources(true);
    let files: Vec<(&str, &str)> = files.iter().map(|(p, t)| (*p, t.as_str())).collect();
    let limits = DocumentLimits::default();
    let (ast, checked) = build_files("imported", &files);
    let (ast, verification, built) = contract((ast, checked));
    let expected = export_result_contract(&ast, &built, &verification, limits).expect("export");
    let (other_ast, other_verification, other) =
        contract(build_files("imported_reversed", &reversed(&files)));
    let actual =
        export_result_contract(&other_ast, &other, &other_verification, limits).expect("export");
    assert_eq!(actual.canonical_bytes(), expected.canonical_bytes());
    let none = DocumentLimits {
        references: 0,
        ..limits
    };
    assert_py_err!(
        export_result_contract(&ast, &built, &verification, none),
        ResultError,
        "DOCUMENT_LIMIT"
    );
    assert_py_err!(
        decode_contract(expected.canonical_bytes(), none),
        ContractDocumentError,
        "LIMIT"
    );
}

/// tests/test_results_portability.py::test_preflight_values_and_records_do_not_enter_json_decoder
///
/// The `json.loads` guard: the Rust preflight counts values and records before it builds any
/// document (`project_result_contract_pure_boundary.rs`).
#[test]
fn test_preflight_values_and_records_do_not_enter_json_decoder() {
    let base = DocumentLimits::default();
    for (data, limits) in [
        (&b"[0,0,0]"[..], DocumentLimits { values: 2, ..base }),
        (&b"{\"x\":{}}"[..], DocumentLimits { records: 1, ..base }),
    ] {
        assert_py_err!(
            decode_contract(data, limits),
            ContractDocumentError,
            "LIMIT"
        );
    }
}

/// tests/test_results_portability.py::test_runtime_grafts_and_saved_bytes_are_distinct
///
/// Each `object()` is a value of the right type from elsewhere: `owner`/`output` from another
/// program's contract, `port`, `declared`, `provenance` and `nullability` from the second leaf,
/// `canonical` from the other program's leaf. The `_pietto_results_correspondence` half is a
/// Python checker (not ported).
#[test]
fn test_runtime_grafts_and_saved_bytes_are_distinct() {
    let (ast, verification, contract) = postgres("portability_grafts");
    let (_, _, foreign) = contract_of_mysql();
    let limits = DocumentLimits::default();
    let exported = export_result_contract(&ast, &contract, &verification, limits).expect("export");
    let leaves = &contract.shape.fields;
    let (Shape::Scalar(first), Shape::Scalar(second)) = (&leaves[0].shape, &leaves[1].shape) else {
        panic!("scalar leaves")
    };
    let Shape::Scalar(foreign_first) = &foreign.shape.fields[0].shape else {
        panic!("scalar leaf")
    };
    let (
        Roots::Project {
            owner,
            output,
            multiplicity,
            ordering,
        },
        Roots::Project {
            owner: other_owner,
            output: other_output,
            ..
        },
    ) = (&contract.roots, &foreign.roots)
    else {
        panic!("plan roots")
    };
    let leaf = |change: &dyn Fn(&Arc<ResultField>) -> Arc<ResultField>| {
        let fields = with_entry(leaves, 0, |leaf| change(leaf));
        graft_arc!(contract, shape = Arc::new(ResultShape { fields }))
    };
    let shape = |s| Shape::Scalar(Arc::new(s));
    let damaged: Vec<(&str, Arc<PiettoResultContract>)> = vec![
        (
            "owner",
            graft_arc!(
                contract,
                roots = Roots::Project {
                    owner: other_owner.clone(),
                    output: output.clone(),
                    multiplicity: *multiplicity,
                    ordering: ordering.clone(),
                }
            ),
        ),
        (
            "output",
            graft_arc!(
                contract,
                roots = Roots::Project {
                    owner: owner.clone(),
                    output: other_output.clone(),
                    multiplicity: *multiplicity,
                    ordering: ordering.clone(),
                }
            ),
        ),
        (
            "port",
            leaf(&|l| graft_arc!(l, port = leaves[1].port.clone())),
        ),
        (
            "canonical",
            leaf(&|l| {
                graft_arc!(
                    l,
                    shape = shape(graft!(first, canonical = foreign_first.canonical.clone()))
                )
            }),
        ),
        (
            "declared",
            leaf(&|l| graft_arc!(l, shape = shape(graft!(first, declared = second.declared)))),
        ),
        (
            "provenance",
            leaf(&|l| graft_arc!(l, provenance = leaves[1].provenance.clone())),
        ),
        (
            "nullability",
            leaf(&|l| graft_arc!(l, nullability = leaves[1].nullability)),
        ),
    ];
    for (part, bad) in damaged {
        decode_contract(exported.canonical_bytes(), limits).expect("saved bytes");
        assert!(
            matches!(
                export_result_contract(&ast, &bad, &verification, limits),
                Err(pietto_results::_project::project_result_contract::Raise::Result(_))
            ),
            "{part}"
        );
    }
}

fn contract_of_mysql() -> Built {
    contract(build_neutral("portability_foreign", &source("mysql")))
}

/// tests/test_results_portability.py::test_small_document_limits_cover_export_decode_and_never_relax
#[test]
fn test_small_document_limits_cover_export_decode_and_never_relax() {
    let (ast, verification, contract) = postgres("portability_limits");
    let base = DocumentLimits::default();
    let exported = export_result_contract(&ast, &contract, &verification, base).expect("export");
    let set = |setting: &str, value: usize| {
        let mut limits = base;
        *match setting {
            "bytes" => &mut limits.bytes,
            "depth" => &mut limits.depth,
            "values" => &mut limits.values,
            "records" => &mut limits.records,
            "text" => &mut limits.text,
            "total_text" => &mut limits.total_text,
            _ => &mut limits.fields,
        } = value;
        limits
    };
    for setting in [
        "bytes",
        "depth",
        "values",
        "records",
        "text",
        "total_text",
        "fields",
    ] {
        let small = set(setting, 1);
        assert_py_err!(
            export_result_contract(&ast, &contract, &verification, small),
            ResultError,
            "DOCUMENT_LIMIT"
        );
        assert_py_err!(
            decode_contract(exported.canonical_bytes(), small),
            ContractDocumentError,
            "LIMIT"
        );
        assert_eq!(limits_for(set(setting, 1_000_000_000)), base, "{setting}");
    }
}
