//! `tests/test_execution_postgres_source_assurance.py` (base `c32efdd`): the native catalog
//! replies `verify_catalog` binds, forged after capture, and the zero-root qualification.

use std::sync::Arc;

use pietto_drivers::Value as Native;
use pietto_exec::_project::project_execution::{
    _description_context, CompiledOwner, ExecutionOutcome, ExecutionRequest,
    PostgresADBCDeploymentPremise, verify_postgres_adbc_deployment,
};
use pietto_exec::_project::project_execution_binding_verification::State;
use pietto_exec::_project::project_execution_binding_verification::atoms_eq;
use pietto_exec::_project::project_execution_postgres::OwnerError;
use pietto_exec::_project::project_execution_postgres_adbc_native::{CONTEXT_SQL, NativeReply};
use pietto_exec::_project::project_execution_source::RetainedSourceRequirement;
use pietto_exec::_project::project_postgres_source_assurance::{
    _relation_catalog, _relation_roots, CatalogNative, CatalogReply, QualifiedOwner,
    SourceQualification, qualify_sources, sql_of,
};
use pietto_exec::_project::project_postgres_source_assurance_verification::{
    CatalogPath, VerifyError, verify_catalog,
};
use pietto_plan::_project::project_sql_emission_parameters::PyValue;
use pyvalue::{PyInt, PyStr};

use super::common::{catalog, values_artifact};
use crate::forge::{artifact, bind, emission, fixture, int, pg_access, prepare_bound, template};

fn text(value: &str) -> PyValue {
    PyValue::Str(PyStr::from(value))
}

fn strings(items: &[&str]) -> Vec<String> {
    items.iter().map(|s| (*s).to_owned()).collect()
}

/// `verify(replies, context, raw)`.
fn verify(
    replies: &[CatalogReply],
    context: &[PyValue],
    raw: &CatalogNative,
) -> Result<Vec<CatalogPath>, VerifyError> {
    verify_catalog(
        &[("public".to_owned(), "items".to_owned())],
        &[int(50000)],
        replies,
        context,
        &strings(&["public", "pg_catalog"]),
        Some(raw),
        &[],
    )
}

/// `CatalogReply(kind, arguments, rows, NativeReply(SQL[kind].encode(), arguments, rows,
/// "NORMAL"))`.
fn reply(kind: &str, arguments: Vec<PyValue>, rows: Vec<Vec<PyValue>>) -> CatalogReply {
    CatalogReply {
        kind: kind.to_owned(),
        native: CatalogNative::Native(Arc::new(NativeReply {
            sql: sql_of(kind).expect("a catalog kind").as_bytes().to_vec(),
            arguments: arguments.clone(),
            rows: rows.clone(),
            terminal: "NORMAL".to_owned(),
        })),
        arguments,
        rows,
    }
}

/// `replace(native, rows=rows)`.
fn native_rows(native: &CatalogNative, rows: Vec<Vec<PyValue>>) -> CatalogNative {
    let CatalogNative::Native(n) = native else {
        panic!("an ADBC native reply")
    };
    CatalogNative::Native(Arc::new(NativeReply {
        sql: n.sql.clone(),
        arguments: n.arguments.clone(),
        rows,
        terminal: n.terminal.clone(),
    }))
}

/// tests/test_execution_postgres_source_assurance.py::test_complete_source_checker_is_native_reply_bound
#[test]
fn test_complete_source_checker_is_native_reply_bound() {
    let (context, raw, replies) = catalog();
    let paths = verify(&replies, &context, &raw).expect("qualified");
    assert_eq!(paths.len(), 1);
    let (path, oid, inherited, a, b, c) = &paths[0];
    assert!(matches!(&path[..], [PyValue::Str(root), PyValue::Int(zero)]
        if root.as_str() == Some("root") && zero == &pyvalue::PyInt::from(0)));
    assert!(atoms_eq(
        &[
            oid.clone(),
            inherited.clone(),
            a.clone(),
            b.clone(),
            c.clone()
        ],
        &[int(50000), PyValue::Bool(true), int(10), int(10), int(10)]
    ));
    for i in 0..replies.len() {
        let mut fewer = replies.clone();
        fewer.remove(i);
        assert_py_err!(verify(&fewer, &context, &raw), ["ExecutionError"]);
    }
    let mut forged = context.clone();
    forged[6] = int(999);
    assert_py_err!(
        verify(&replies, &forged, &raw),
        ["ExecutionError"],
        "NATIVE_CONTEXT"
    );
}

/// tests/test_execution_postgres_source_assurance.py::test_temporal_catalog_reply_cannot_be_an_unconsumed_native_extra
#[test]
fn test_temporal_catalog_reply_cannot_be_an_unconsumed_native_extra() {
    let (context, raw, mut replies) = catalog();
    replies.push(reply(
        "temporal_attributes",
        vec![int(50000)],
        vec![vec![text("id"), int(20), int(-1)]],
    ));
    assert_py_err!(
        verify(&replies, &context, &raw),
        ["ExecutionError"],
        "EXTRA_REPLY"
    );
}

/// tests/test_execution_postgres_source_assurance.py::test_unqualified_read_paths_and_copied_native_forgeries
#[test]
fn test_unqualified_read_paths_and_copied_native_forgeries() {
    for change in [
        "extra",
        "native_reply",
        "foreign_root",
        "custom_io",
        "extension_io",
        "virtual",
        "rls",
        "scope",
    ] {
        let (context, raw, source) = catalog();
        let mut replies = source.clone();
        if change == "extra" {
            replies.push(reply("children", vec![int(999)], vec![]));
        } else if change == "scope" {
            assert_py_err!(
                verify_catalog(
                    &[("public".to_owned(), "items".to_owned())],
                    &[int(50000)],
                    &replies,
                    &context,
                    &strings(&["public"]),
                    Some(&raw),
                    &[],
                ),
                ["ExecutionError"]
            );
            continue;
        } else {
            let kind = match change {
                "custom_io" | "extension_io" => "function",
                "virtual" => "attributes",
                _ => "relation",
            };
            let i = (replies.iter())
                .position(|r| {
                    r.kind == kind && (kind != "function" || atoms_eq(&r.arguments, &[int(460)]))
                })
                .expect("the reply");
            let old = replies[i].clone();
            let mut row = old.rows[0].clone();
            match change {
                "native_reply" => row[5] = int(99),
                "foreign_root" => row[2] = text("elsewhere"),
                "custom_io" => row[1] = text("public"),
                "extension_io" => row[14] = PyValue::Bool(true),
                "virtual" => {
                    row.truncate(4);
                    row.extend([text("v"), text("{FUNCEXPR :funcid 999}")]);
                }
                "rls" => row[6] = PyValue::Bool(true),
                _ => unreachable!(),
            }
            let changed = vec![row];
            let native = if change == "native_reply" {
                old.native.clone()
            } else {
                native_rows(&old.native, changed.clone())
            };
            replies[i] = CatalogReply {
                rows: changed,
                native,
                ..old
            };
        }
        let raised = crate::forge::raised(verify(&replies, &context, &raw));
        assert_eq!(raised.class, "ExecutionError", "{change}: {raised:?}");
    }
}

/// `replies` with one more column of `public.items`, and the replies for its type. Synthetic
/// catalog OIDs; names, signatures and closed native replies are checked here, while the PG
/// campaign observes the actual catalog OIDs. `functions` are the type's input and output
/// functions as `(name, arguments, output, volatility)`, from OID 60000.
fn with_column(
    replies: &[CatalogReply],
    column: &str,
    (oid, name): (i64, &str),
    functions: [(&str, &str, i64, &str); 4],
) -> Vec<CatalogReply> {
    let mut replies = replies.to_vec();
    let at = (replies.iter().position(|r| r.kind == "attributes")).expect("attributes");
    let attribute = replies[at].clone();
    let mut attributes = attribute.rows.clone();
    attributes.push(vec![
        int(2),
        text(column),
        int(oid),
        int(0),
        text(""),
        PyValue::None,
    ]);
    replies[at] = CatalogReply {
        rows: attributes.clone(),
        native: native_rows(&attribute.native, attributes),
        ..attribute
    };
    let mut type_row = vec![
        int(oid),
        text("pg_catalog"),
        text(name),
        text("b"),
        int(0),
        int(0),
    ];
    type_row.extend((60000..60004).map(int));
    type_row.push(PyValue::Bool(false));
    replies.push(reply("type", vec![int(oid)], vec![type_row]));
    for (oid, (name, arguments, output, volatility)) in (60000..).zip(functions) {
        replies.push(reply(
            "function",
            vec![int(oid)],
            vec![vec![
                int(oid),
                text("pg_catalog"),
                text(name),
                text("internal"),
                text(name),
                PyValue::None,
                text(arguments),
                int(output),
                text(volatility),
                PyValue::Bool(false),
                text("f"),
                PyValue::Bool(false),
                PyValue::None,
                int(0),
                PyValue::Bool(false),
            ]],
        ));
    }
    replies
}

/// tests/test_execution_postgres_source_assurance.py::test_date_source_requires_exact_builtin_io_even_beside_other_columns
#[test]
fn test_date_source_requires_exact_builtin_io_even_beside_other_columns() {
    let (context, raw, original) = catalog();
    let replies = with_column(
        &original,
        "day",
        (1082, "date"),
        [
            ("date_in", "2275", 1082, "s"),
            ("date_out", "1082", 2275, "s"),
            ("date_recv", "2281", 1082, "i"),
            ("date_send", "1082", 17, "i"),
        ],
    );
    let tagged = |paths: Vec<CatalogPath>| format!("{paths:?}");
    assert_eq!(
        tagged(verify(&replies, &context, &raw).expect("with a date column")),
        tagged(verify(&original, &context, &raw).expect("original"))
    );
    let index = (replies.iter())
        .position(|r| r.kind == "function" && atoms_eq(&r.arguments, &[int(60000)]))
        .expect("date_in");
    for (position, value) in [
        (1, text("public")),
        (4, text("timestamp_in")),
        (6, text("23")),
        (7, int(20)),
        (14, PyValue::Bool(true)),
    ] {
        let mut damaged = replies.clone();
        let mut row = damaged[index].rows[0].clone();
        row[position] = value;
        damaged[index] = reply("function", damaged[index].arguments.clone(), vec![row]);
        assert_py_err!(verify(&damaged, &context, &raw), ["ExecutionError"]);
    }
}

/// A field is a `pg_char` exactly where its column is a `char(n)`: the statement casts such a
/// column to text, so neither its result nor a filter shows the type.
#[test]
fn a_char_field_needs_a_char_column() {
    let (context, raw, original) = catalog();
    let (source, contract, policy) = fixture("bag/postgres");
    let columns = [
        (
            (25, "text"),
            [
                ("textin", "2275", 25, "i"),
                ("textout", "25", 2275, "i"),
                ("textrecv", "2281", 25, "s"),
                ("textsend", "25", 17, "s"),
            ],
        ),
        (
            (1043, "varchar"),
            [
                ("varcharin", "2275 26 23", 1043, "i"),
                ("varcharout", "1043", 2275, "i"),
                ("varcharrecv", "2281 26 23", 1043, "s"),
                ("varcharsend", "1043", 17, "s"),
            ],
        ),
        (
            (1042, "bpchar"),
            [
                ("bpcharin", "2275 26 23", 1042, "i"),
                ("bpcharout", "1042", 2275, "i"),
                ("bpcharrecv", "2281 26 23", 1042, "s"),
                ("bpcharsend", "1042", 17, "s"),
            ],
        ),
    ];
    for storage in [
        r#"{"kind":"pg_text"}"#,
        r#"{"kind":"pg_varchar","length":64}"#,
        r#"{"kind":"pg_char","length":64}"#,
    ] {
        let contract = contract.replace(r#"{"kind":"pg_text"}"#, storage);
        let contract = contract.replace("phase66 source é", "items");
        let sources = artifact(&emission(&source, &contract, policy))
            .fields()
            .sources()
            .to_vec();
        let column = &sources[0].fields[2].column;
        let qualify = |replies: &[CatalogReply]| {
            verify_catalog(
                &[("public".to_owned(), "items".to_owned())],
                &[int(50000)],
                replies,
                &context,
                &strings(&["public", "pg_catalog"]),
                Some(&raw),
                &sources,
            )
        };
        let char = storage.contains("pg_char");
        for (typ, functions) in columns {
            let qualified = qualify(&with_column(&original, column, typ, functions));
            if char == (typ.1 == "bpchar") {
                qualified.unwrap_or_else(|e| panic!("{storage} {typ:?}: {e:?}"));
            } else {
                assert_py_err!(
                    qualified,
                    ["ExecutionError"],
                    "^POSTGRES_SOURCE_COLUMN_TYPE$"
                );
            }
        }
        // A missing column is the server's refusal, but nothing shows it for a cast.
        assert_eq!(qualify(&original).is_err(), char, "{storage}");
    }
}

/// A route owner with fixed attributes over a fixed catalog (Python's `SimpleNamespace` owner
/// with `_catalog_read` from a lookup of the replies).
struct Owner {
    request: Arc<ExecutionRequest>,
    context: Vec<PyValue>,
    replies: Vec<CatalogReply>,
    qualification: Option<Arc<SourceQualification>>,
    /// The session context's native reply (`_native_context`), when the owner holds one.
    native: Option<CatalogNative>,
}
impl CompiledOwner for Owner {
    fn owner_route(&self) -> &'static str {
        "postgres_adbc"
    }
    fn request(&self) -> Arc<ExecutionRequest> {
        self.request.clone()
    }
    fn captured(&self) -> State {
        State::default()
    }
    fn outcome(&self) -> ExecutionOutcome {
        unreachable!("never read by qualify_sources")
    }
    fn qualified(&self) -> bool {
        self.qualification.is_some()
    }
    fn context_open(&self) -> bool {
        true
    }
    fn guard_states(&self) -> Option<Vec<String>> {
        None
    }
    fn closed(&self) -> bool {
        false
    }
    fn transaction(&self) -> String {
        "OPEN".to_owned()
    }
    fn guarded_request(
        &self,
    ) -> Option<Arc<pietto_exec::_project::project_guard_runtime::GuardedExecutionRequest>> {
        None
    }
    fn refined_request(
        &self,
    ) -> Option<Arc<pietto_exec::_project::project_refinement_enumeration::RefinedExecutionRequest>>
    {
        None
    }
    fn source_admissions(
        &self,
    ) -> Option<Arc<pietto_exec::_project::project_execution_source::SourceAdmissions>> {
        None
    }
}
impl QualifiedOwner for Owner {
    fn owner_id(&self) -> u64 {
        1
    }
    fn owner_request(&self) -> &Arc<ExecutionRequest> {
        &self.request
    }
    fn owner_requirements(&self) -> &[Arc<RetainedSourceRequirement>] {
        &[]
    }
    fn owner_qualification(&self) -> Option<&Arc<SourceQualification>> {
        self.qualification.as_ref()
    }
    fn set_qualification(&mut self, qualification: Arc<SourceQualification>) {
        self.qualification = Some(qualification);
    }
    fn qualification_context(
        &self,
    ) -> Result<Vec<pietto_drivers::Value>, pietto_exec::_project::project_execution::ExecutionError>
    {
        Ok(self.context.iter().map(driver_value).collect())
    }
    fn checkpoint(&self) -> Result<(), OwnerError> {
        Ok(())
    }
    fn check_connection(&self) -> Result<(), OwnerError> {
        Ok(())
    }
    fn catalog_read(
        &mut self,
        sql: &str,
        arguments: &[PyValue],
    ) -> Result<CatalogNative, OwnerError> {
        let found = (self.replies.iter())
            .find(|r| sql_of(&r.kind) == Some(sql) && atoms_eq(&r.arguments, arguments))
            .unwrap_or_else(|| panic!("KeyError: {sql} {arguments:?}"));
        Ok(found.native.clone())
    }
    fn context_native(&self) -> Option<CatalogNative> {
        self.native.clone()
    }
    fn native_owned(&self, _native: &CatalogNative) -> bool {
        true
    }
}

fn driver_value(value: &PyValue) -> pietto_drivers::Value {
    match value {
        PyValue::Int(i) => pietto_drivers::Value::Int(i.clone()),
        PyValue::Str(t) => pietto_drivers::Value::Str(t.clone()),
        PyValue::Bool(b) => pietto_drivers::Value::Bool(*b),
        PyValue::None => pietto_drivers::Value::None,
        other => panic!("not a context value: {other:?}"),
    }
}

/// An ADBC request over a statement that reads no relation, with a premise naming `schemas`
/// (Python's `SimpleNamespace` request: `route`, `access`, `artifact` without sources and the
/// premise).
fn zero_source_request(schemas: &[&str]) -> Arc<ExecutionRequest> {
    let base = prepare_bound(&bind(&template(), &[2]), pg_access()).expect("accepted");
    let access = match &base.access {
        pietto_exec::py::PostgresAccessOrMySQLAccess::PostgresAccess(a) => a.clone(),
        _ => panic!("a PostgreSQL access"),
    };
    let artifact = values_artifact();
    assert_eq!(
        artifact.fields().sources().len(),
        0,
        "a zero-source statement"
    );
    Arc::new(replace!(
        crate::forge::copy_request(&base),
        artifact = artifact,
        route = "postgres_adbc".to_owned(),
        postgres_deployment = None,
        postgres_adbc_deployment = Some(Arc::new(PostgresADBCDeploymentPremise {
            access,
            sources: vec![],
            schemas: strings(schemas),
            route: "postgres_adbc".to_owned(),
            basis: "EXPLICIT_MANAGED_DEPLOYMENT_PREMISE".to_owned(),
            verify_keys: false,
        }))
    ))
}

/// tests/test_execution_postgres_source_assurance.py::test_role_depth_exhaustion_is_explicit_in_both_traversals
///
/// Stub route: Python stubs `verify_postgres_adbc_deployment`; here the owner's request is an
/// ADBC request over a zero-source statement whose premise passes it, so discovery reaches the
/// role traversal as Python's does.
#[test]
fn test_role_depth_exhaustion_is_explicit_in_both_traversals() {
    let (context, raw, old) = catalog();
    let mut replies: Vec<_> = (old.into_iter())
        .filter(|r| r.kind != "role" && r.kind != "members")
        .collect();
    for i in 10..76 {
        replies.push(reply(
            "role",
            vec![int(i)],
            vec![vec![
                int(i),
                text(&format!("r{i}")),
                PyValue::Bool(false),
                PyValue::Bool(true),
                PyValue::Bool(false),
            ]],
        ));
        let members = if i < 75 {
            vec![vec![
                int(i + 1),
                int(i),
                int(10),
                PyValue::Bool(false),
                PyValue::Bool(true),
                PyValue::Bool(false),
            ]]
        } else {
            vec![]
        };
        replies.push(reply("members", vec![int(i)], members));
    }
    assert_py_err!(
        verify(&replies, &context, &raw),
        ["ExecutionError"],
        "RESOURCE_LIMIT"
    );
    let mut owner = Owner {
        request: zero_source_request(&["pg_catalog"]),
        context,
        replies,
        qualification: None,
        native: None,
    };
    assert_py_err!(
        qualify_sources(&mut owner),
        ["ExecutionError"],
        "RESOURCE_LIMIT"
    );
}

/// tests/test_execution_postgres_source_assurance.py::test_a_zero_root_statement_is_qualified_by_its_session_context_alone
///
/// `SourceQualification`'s two relation facts are its `__post_init__`'s `_relation_roots` and
/// `_relation_catalog`. Stub route for `qualify_sources`: Python stubs the request's premise
/// checks and supplies a `("public",)` premise; here the premise is a real ADBC premise naming
/// `("public",)`, refused with the same code by the same rule (a zero-root statement's premise
/// must name pg_catalog).
#[test]
fn test_a_zero_root_statement_is_qualified_by_its_session_context_alone() {
    let (context, raw, replies) = catalog();
    let roles: Vec<_> = (replies.into_iter())
        .filter(|r| r.kind == "role" || r.kind == "members")
        .collect();
    let catalog_only = strings(&["pg_catalog"]);
    let found = verify_catalog(&[], &[], &roles, &context, &catalog_only, Some(&raw), &[]);
    assert!(found.expect("qualified").is_empty());
    for (index, value) in [
        (0, int(180005)),
        (8, text("read committed")),
        (9, text("off")),
        (11, text("public")),
        (13, text("0")),
        (14, text("German, DMY")),
    ] {
        let mut other = context.clone();
        other[index] = value;
        let native = CatalogNative::Native(Arc::new(NativeReply {
            sql: CONTEXT_SQL.as_bytes().to_vec(),
            arguments: vec![],
            rows: vec![other.clone()],
            terminal: "NORMAL".to_owned(),
        }));
        assert_py_err!(
            verify_catalog(&[], &[], &roles, &other, &catalog_only, Some(&native), &[]),
            ["ExecutionError"],
            "NATIVE_CONTEXT"
        );
    }
    assert_eq!(
        (_relation_roots(&[]), _relation_catalog(&[])),
        ("NONE".to_owned(), "NOT_CATALOG_CHECKED".to_owned())
    );
    let rooted = [("public".to_owned(), "items".to_owned())];
    assert_eq!(
        (_relation_roots(&rooted), _relation_catalog(&rooted)),
        ("PRESENT".to_owned(), "CHECKED".to_owned())
    );
    let mut owner = Owner {
        request: zero_source_request(&["public"]),
        context,
        replies: roles,
        qualification: None,
        native: None,
    };
    assert_py_err!(
        qualify_sources(&mut owner),
        ["ExecutionError"],
        "POSTGRES_ADBC_DEPLOYMENT_PREMISE_SCOPE"
    );
}

/// A view that divides can fail a statement with the SQLSTATE of the statement's own division, so
/// the qualification says it; one that only widens an `Int` cannot.
#[test]
fn a_qualification_says_whether_a_source_computes_an_int_that_can_fail() {
    let (_, _, replies) = catalog();
    let mut row = (replies.iter())
        .find(|reply| reply.kind == "function")
        .expect("a function")
        .rows[0]
        .clone();
    for (name, expected) in [("int8div", true), ("int48", false)] {
        row[2] = text(name);
        let mut called = replies.clone();
        called.push(reply("function", vec![int(9)], vec![row.clone()]));
        let request = zero_source_request(&["pg_catalog"]);
        let record = SourceQualification::new(0, request, vec![], vec![], called, vec![]);
        assert_eq!(record.computes_int(), expected, "{name}");
    }
}

/// tests/test_execution_postgres_source_assurance.py::test_an_adbc_premise_for_a_zero_source_statement_names_pg_catalog
#[test]
fn test_an_adbc_premise_for_a_zero_source_statement_names_pg_catalog() {
    verify_postgres_adbc_deployment(&zero_source_request(&["pg_catalog"])).expect("pg_catalog");
    assert_py_err!(
        verify_postgres_adbc_deployment(&zero_source_request(&["public"])),
        ["ExecutionError"],
        "POSTGRES_ADBC_DEPLOYMENT_PREMISE_SCOPE"
    );
}

/// tests/test_execution_postgres_source_assurance.py::test_postgres_source_description_retains_profile_and_omits_fresh_context
///
/// Python stubbed `verify_compiled_owner` and `source_read_columns` and described a
/// `SimpleNamespace` owner (route `postgres_rows`) whose closure and observations are empty, so
/// only the context row varies: the consumer is `compiled_source_description`'s context step,
/// `_description_context` (INDEX §4 stub route).
#[test]
fn test_postgres_source_description_retains_profile_and_omits_fresh_context() {
    let int = |n: i64| Native::Int(PyInt::from(n));
    let s = |t: &str| Native::Str(PyStr::from(t));
    let context = vec![
        int(180006),
        s("db"),
        s("reader"),
        s("reader"),
        int(10),
        int(100),
        int(200),
        s("42"),
        s("repeatable read"),
        s("on"),
        s("UTF8"),
        s("pg_catalog"),
        s("UTC"),
        s("1"),
        s("ISO, MDY"),
        s("on"),
        s("127.0.0.1"),
        int(5432),
        s("start"),
    ];
    let describe = |value: &[Native]| _description_context("postgres_rows", Some(value)).unwrap();
    let with = |at: usize, value: Native| {
        let mut changed = context.clone();
        changed[at] = value;
        changed
    };
    let baseline = describe(&context);
    assert_ne!(describe(&with(14, s("ISO, YMD"))), baseline);
    assert_ne!(describe(&with(15, s("off"))), baseline);
    let mut fresh = context.clone();
    fresh.splice(16.., [s("127.0.0.2"), int(5433), s("later")]);
    assert_eq!(describe(&fresh), baseline);
}

/// `len(repr(rows).encode())` of a catalog reply's rows (its cells are ints, texts, bools and
/// None), as discovery counts a reply's bytes.
fn repr_size(rows: &[Vec<PyValue>]) -> usize {
    let value = |v: &PyValue| match v {
        PyValue::None => "None".to_owned(),
        PyValue::Bool(b) => (if *b { "True" } else { "False" }).to_owned(),
        PyValue::Int(n) => n.decimal_unlimited(),
        PyValue::Str(s) => pyvalue::repr::repr_str(s),
        other => panic!("not a catalog cell: {other:?}"),
    };
    let tuple = |items: Vec<String>| {
        let comma = if items.len() == 1 { "," } else { "" };
        format!("({}{comma})", items.join(", "))
    };
    tuple(
        rows.iter()
            .map(|row| tuple(row.iter().map(value).collect()))
            .collect(),
    )
    .len()
}

/// Discovery refuses a catalog only past `min(MAX_CATALOG_BYTES, limits.max_bytes)`: replies of
/// exactly `max_bytes` bytes qualify, one byte less is a resource refusal (0.2.3
/// `project_postgres_source_assurance.py:323`, `catalog_bytes > min(...)`; lane mutgap-core4,
/// exec-026).
#[test]
fn test_a_catalog_of_exactly_the_byte_limit_qualifies() {
    use pietto_exec::_project::project_execution::ExecutionLimits;
    let (context, raw, replies) = catalog();
    let roles: Vec<_> = (replies.into_iter())
        .filter(|r| r.kind == "role" || r.kind == "members")
        .collect();
    let owner = |max_bytes: Option<i64>| {
        let mut request = zero_source_request(&["pg_catalog"]);
        if let Some(max_bytes) = max_bytes {
            let limits = ExecutionLimits {
                max_bytes,
                ..ExecutionLimits::default()
            };
            request = Arc::new(replace!(
                crate::forge::copy_request(&request),
                limits = Arc::new(limits)
            ));
        }
        Owner {
            request,
            context: context.clone(),
            replies: roles.clone(),
            qualification: None,
            native: Some(raw.clone()),
        }
    };
    let mut unlimited = owner(None);
    qualify_sources(&mut unlimited).expect("qualified");
    let read = &unlimited
        .qualification
        .as_ref()
        .expect("a qualification")
        .replies;
    let size: usize = read.iter().map(|r| repr_size(&r.rows)).sum();
    assert!(size > 0);
    let size = i64::try_from(size).expect("a size");
    qualify_sources(&mut owner(Some(size))).expect("exactly the limit qualifies");
    assert_py_err!(
        qualify_sources(&mut owner(Some(size - 1))),
        ["ExecutionError"],
        "RESOURCE_LIMIT"
    );
}
