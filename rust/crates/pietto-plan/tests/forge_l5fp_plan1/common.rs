//! Lane helpers: `_pietto_plan_differential`'s `construction`, `assessment`, `_field`,
//! `_record` and `_change`, and `test_harness_plan_conformance.py`'s `_relation_product` and
//! `_reject_changed`.

use std::sync::Arc;

use pietto_ast::ast_nodes::NodeId;
use pietto_observe::_project::project_sql_plan_portable_schema::{
    Data, Document, Field, Record, Tag, Value,
};
use pietto_observe::_project::project_sql_plan_pure_boundary::{
    Status, evaluate_project_sql_plan_document,
};
use pietto_plan::_project::project_sql_plan::ProjectSQLPlan;
use pietto_plan::_project::project_sql_plan_literals::ProjectSQLLiteralPolicy;
use pietto_plan::_project::project_sql_plan_portable::{
    Key, ProjectSQLPlanPortable, build_project_sql_plan_portable, verify_project_sql_plan_portable,
};
use pietto_plan::_project::project_sql_plan_requirements::{
    build_project_sql_requirement_report, verify_project_sql_requirement_report,
};
use pietto_plan::_project::project_sql_plan_target_assessment::{
    ProjectSQLTargetAssessmentVerification, build_project_sql_target_assessment,
    prepare_project_sql_target_request, verify_project_sql_target_assessment,
};
use pietto_plan::_project::project_sql_plan_verification::ProjectSQLPlanVerification;
use pietto_plan::py::ProjectSQLPlanOrProjectSQLPlanUnavailable as Plan;
use pietto_semantic::semantic::capability_inventory as inventory;
use pietto_semantic::semantic::capability_profiles::{
    CapabilityProfileFactOccurrence, CapabilityProfileIdentity, CapabilityProfileKind,
    CapabilityProfileReference, CapabilityProfileSchemaVersion, CapabilityProfileTarget,
    CapabilityProfileTargetKind, StaticCapabilityProfile,
};
use pyvalue::PyStr;

use crate::forge::{self, Roots};

pub const BIND_SAFE: ProjectSQLLiteralPolicy = ProjectSQLLiteralPolicy::BindSafeLiterals;
pub use crate::forge::PRESERVE;

/// The sources `stage2/prep/l5fp-plan1/dump_harness_sources.py` printed (0.2.3 oracle venv).
pub const CONTROL: &str = "shape Row:\n    id: Int\nsource rows: Row = postgres.table(\"rows\")\nquery result:\n    from rows\n    select:\n        id\n";
pub const ROW_SHARED: &str = "shape Row:\n    id: Int\nsource rows: Row = postgres.table(\"rows\")\nquery result:\n    from rows\n    let a = 1\n    let b = 1.0\n    let c = True\n    let d = \"text\"\n    where True and 1 == 1 and 1.0 > 0.0 and \"x\" == \"x\"\n    select:\n        n = -3\n        z = -0.0\n        f = 1.25\n        t = \"\u{e9}\\n\u{1f600}\"\n        flag = False\n        huge = 123456789012345678901234567890123456789\n        first = a\n        again = a\n";
pub const MIXED_QUALIFY: &str = "shape Row:\n    id: Int\n    value: Int | None\n    flag: Bool | None\n    id_key = unique(id)\nsource rows: Row = postgres.table(\"rows\")\nquery result:\n    from rows\n    select:\n        id\n        w = row_number() window(order by id)\n    qualify:\n        row_number() window(order by id) <= 3 and w <= 2\n";
const JOIN_HEAD: &str = "shape Row:\n    id: Int\n    key: Int | None\n    id_key = unique(id)\n    allow_any: Bool | None\nsource lhs: Row = postgres.table(\"lhs\")\nsource rhs: Row = postgres.table(\"rhs\")\nrelationship Link(l: Row, r: Row):\n    l.id == r.id\n";
pub const PATH_UNIQUE: &str = "shape LeftRow:\n    id: Int\n    key = unique(id)\nshape RightRow:\n    id: Int\n    key = unique(id)\nsource lhs: LeftRow = postgres.table(\"lhs\")\nsource rhs: RightRow = postgres.table(\"rhs\")\nrelationship Link(l: LeftRow, r: RightRow):\n    l.id == r.id\nquery result:\n    from lhs\n    let mid = rhs\n    inner join mid on Link(lhs, mid)\n    let r = lhs\n    inner join r on Link(r, mid)\n    select:\n        id = lhs.id\n";
pub const ORDERING_PAIR: &str = "shape Row:\n    id: Int\n    other: Int | None\n    id_key = unique(id)\nsource rows: Row = postgres.table(\"rows\")\ntable first:\n    from rows\n    select:\n        id\n        other\n    order by:\n        id desc\n        other\n    limit 1\ntable second:\n    from rows\n    select:\n        id\n        other\n    order by:\n        other asc\n        id desc\n    limit 1\nquery result:\n    from first\n    let r = second\n    cross join r\n    select:\n        first_id = first.id\n        second_id = r.id\n";

/// `join_source(kind)` for `inner` (`on True`) and `cross`.
pub fn join_source(kind: &str) -> String {
    let join = match kind {
        "cross" => "    cross join r\n".to_owned(),
        other => format!("    {other} join r on True\n"),
    };
    format!(
        "{JOIN_HEAD}query result:\n    from lhs\n    let r = rhs\n{join}    select:\n        id = lhs.id\n"
    )
}

/// `CORPUS`'s `proof_right_global` (policy `preserve_literals`).
pub fn proof_right_global() -> String {
    format!(
        "{JOIN_HEAD}table upstream:\n    from lhs\n    let r = rhs\n    inner join r on lhs.id == r.id\n    select:\n        total = count()\nquery result:\n    from lhs\n    let r = upstream\n    inner join r on True\n    select:\n        id = lhs.id\n"
    )
}

/// The verified plan of a verification.
pub fn plan_of(verified: &ProjectSQLPlanVerification) -> Arc<ProjectSQLPlan> {
    match &verified.plan {
        Plan::ProjectSQLPlan(plan) => plan.clone(),
        Plan::ProjectSQLPlanUnavailable(_) => panic!("plan unavailable"),
    }
}

/// `construction(workspace, source, policy, requests=requests)`.
pub fn construction(
    name: &str,
    source: &str,
    policy: ProjectSQLLiteralPolicy,
    requests: Option<&str>,
) -> (Roots, Arc<ProjectSQLPlanVerification>) {
    let roots = match requests {
        None => forge::roots(name, source),
        Some("direct") => forge::joined_roots(name, source),
        Some("result_direct") => forge::many_requests(name, &[source], &|_, completed| {
            let selected: Vec<_> = (forge::requests(completed).into_iter())
                .filter(|r| r.owner.identity.declared_name == "result")
                .collect();
            assert_eq!(selected.len(), 1);
            selected
        })
        .remove(0),
        Some(other) => panic!("request mode {other}"),
    };
    assert!(roots.completed.ok, "{:?}", roots.completed.diagnostics);
    let plan = roots.plan(policy);
    let verified = roots
        .verify(&Plan::ProjectSQLPlan(plan), policy)
        .expect("verification");
    assert!(verified.verified(), "{:?}", verified.issues);
    (roots, verified)
}

/// `assessment(verified, mode)` for the modes `partial`, `applicable` and `mismatch`.
pub fn assessment(
    roots: &Roots,
    verified: &Arc<ProjectSQLPlanVerification>,
    mode: &str,
) -> Arc<ProjectSQLTargetAssessmentVerification> {
    let target = |release| {
        Arc::new(
            CapabilityProfileTarget::new(
                CapabilityProfileTargetKind::Database,
                "postgresql",
                release,
                None,
                None,
            )
            .expect("target"),
        )
    };
    let database = target("18");
    let identity = CapabilityProfileIdentity::new("phase65", "portable-probe").expect("identity");
    let reference =
        Arc::new(CapabilityProfileReference::new(Arc::new(identity), "profile-1").expect("ref"));
    let facts: Vec<_> = match mode {
        "applicable" | "mismatch" => (inventory::_LOGICAL_TYPE_FACTS.iter())
            .filter(|f| f.key.subject.as_deref() == Some("Int"))
            .cloned()
            .collect(),
        "partial" => Vec::new(),
        other => panic!("assessment mode {other}"),
    };
    assert!(mode == "partial" || facts.len() == 1);
    let occurrences = (facts.into_iter().enumerate())
        .map(|(i, fact)| {
            Arc::new(
                CapabilityProfileFactOccurrence::new(reference.clone(), i as i64, fact)
                    .expect("occurrence"),
            )
        })
        .collect();
    let profile = Arc::new(
        StaticCapabilityProfile::new(
            CapabilityProfileSchemaVersion::ProfileV1,
            reference,
            if mode == "mismatch" {
                target("17")
            } else {
                database.clone()
            },
            CapabilityProfileKind::Base,
            Vec::new(),
            occurrences,
        )
        .expect("profile"),
    );
    let request = prepare_project_sql_target_request(Some(&database), Some(&profile), &[], None)
        .expect("request");
    let product =
        build_project_sql_target_assessment(&roots.ast, verified, &request, None).expect("build");
    let checked = verify_project_sql_target_assessment(&roots.ast, &product, verified, &request)
        .expect("verify");
    assert!(checked.verified(), "{:?}", checked.issues);
    checked
}

/// `_relation_product(path, source, policy)`: the portable product with its own requirement
/// report and a partial target assessment (which builds a second report).
pub fn relation_product(
    name: &str,
    source: &str,
    policy: ProjectSQLLiteralPolicy,
) -> (
    Roots,
    Arc<ProjectSQLPlanVerification>,
    Arc<ProjectSQLPlanPortable>,
) {
    let (roots, verified) = construction(name, source, policy, None);
    let supplied = assessment(&roots, &verified, "partial");
    let report = build_project_sql_requirement_report(&roots.ast, &verified).expect("report");
    let checked =
        verify_project_sql_requirement_report(&roots.ast, &report, &verified).expect("checked");
    assert!(checked.verified());
    let product = build_project_sql_plan_portable(
        &roots.ast,
        &verified,
        Some(&checked),
        None,
        Some(&supplied),
    )
    .expect("portable");
    assert!(!Arc::ptr_eq(&report, &supplied.assessment.report));
    assert!(
        verify_project_sql_plan_portable(&roots.ast, &product, &verified, Some(&supplied))
            .expect("portable verification")
            .verified()
    );
    (roots, verified, product)
}

/// `portable.build_project_sql_plan_portable(verified)`, verified.
pub fn portable(
    roots: &Roots,
    verified: &Arc<ProjectSQLPlanVerification>,
) -> Arc<ProjectSQLPlanPortable> {
    let product =
        build_project_sql_plan_portable(&roots.ast, verified, None, None, None).expect("portable");
    assert!(
        verify_project_sql_plan_portable(&roots.ast, &product, verified, None)
            .expect("portable verification")
            .verified()
    );
    product
}

/// The record bound to the object at `address` (`_record`: `value is original`).
fn record_by(product: &ProjectSQLPlanPortable, wanted: impl Fn(&Key) -> bool) -> &Record {
    let refs: Vec<_> = (product.bindings.iter())
        .filter(|(_, key)| wanted(key))
        .map(|(r, _)| r)
        .collect();
    assert_eq!(refs.len(), 1, "one binding");
    let mut found = (product.document.records.iter()).filter(|r| &r.r#ref == refs[0]);
    let record = found.next().expect("record");
    assert!(found.next().is_none(), "one record");
    record
}

/// `_record(product, value)` of an `Arc`-held runtime object.
pub fn record<'p, T: ?Sized>(product: &'p ProjectSQLPlanPortable, value: &Arc<T>) -> &'p Record {
    let address = Arc::as_ptr(value).cast::<()>() as usize;
    record_by(
        product,
        |key| matches!(key, Key::Rec(a, _) if *a == address),
    )
}

/// `_record(product, node)` of an AST node.
pub fn node_record(product: &ProjectSQLPlanPortable, raw: NodeId) -> &Record {
    record_by(product, |key| *key == Key::Node(raw))
}

/// `_field(record, name)`.
pub fn field<'r>(record: &'r Record, name: &str) -> &'r Value {
    let name = PyStr::from(name);
    let mut found = (record.fields.iter()).filter(|f| f.name == name);
    let value = &found.next().expect("field").value;
    assert!(found.next().is_none(), "one field");
    value
}

/// The items of a SEQUENCE value.
pub fn items(value: &Value) -> &[Value] {
    match (&value.tag, &value.data) {
        (Tag::Sequence, Data::Items(items)) => items,
        other => panic!("not a sequence: {other:?}"),
    }
}

pub fn sequence(items: Vec<Value>) -> Value {
    Value {
        tag: Tag::Sequence,
        data: Data::Items(items),
    }
}

pub fn integer(text: &str) -> Value {
    Value {
        tag: Tag::Integer,
        data: Data::Text(PyStr::from(text)),
    }
}

pub fn enum_value(text: &str) -> Value {
    Value {
        tag: Tag::Enum,
        data: Data::Text(PyStr::from(text)),
    }
}

/// `schema.Value(schema.Tag.REF, record.ref)`.
pub fn ref_to(record: &Record) -> Value {
    Value {
        tag: Tag::Ref,
        data: Data::Ref(record.r#ref.clone()),
    }
}

/// `_change(document, record, name, value)`.
pub fn change(document: &Document, record: &Record, name: &str, value: Value) -> Document {
    let position = (document.records.iter())
        .position(|r| r.r#ref == record.r#ref)
        .expect("current");
    let current = &document.records[position];
    assert!(current.kind == record.kind && *field(current, name) != value);
    let key = PyStr::from(name);
    let changed = Record {
        fields: (current.fields.iter())
            .map(|f| match f.name == key {
                true => Field {
                    name: f.name.clone(),
                    value: value.clone(),
                },
                false => f.clone(),
            })
            .collect(),
        ..current.clone()
    };
    Document {
        records: forge::with_entry(&document.records, position, |_| changed),
        ..document.clone()
    }
}

/// `_reject_changed(product, record, name, replacement)`.
pub fn reject_changed(product: &ProjectSQLPlanPortable, record: &Record, name: &str, value: Value) {
    let document = change(&product.document, record, name, value.clone());
    let changed: Vec<_> = (document.records.iter())
        .filter(|r| r.r#ref == record.r#ref)
        .collect();
    assert!(changed.len() == 1 && *field(changed[0], name) == value);
    let outcome = evaluate_project_sql_plan_document(&document);
    assert_eq!(outcome.status, Status::InvalidRelation, "{name}");
    assert!(outcome.canonical_bytes.is_none());
}
