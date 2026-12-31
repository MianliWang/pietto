//! `tests/test_execution_postgres_source_assurance.py` (base `c32efdd`): the native catalog
//! replies `verify_catalog` binds, forged after capture, and the zero-root qualification.

use std::collections::BTreeSet;
use std::sync::Arc;

use pietto_drivers::Value as Native;
use pietto_emit::_project::project_catalog_storage::{ColumnType, EnumType};
use pietto_emit::_project::project_premise_proof::{RelationFacts, RelationPremises};
use pietto_emit::_project::project_sql_emission_contract::BoundSource;
use pietto_exec::_project::project_check_execution::{ROLLBACK_TO_SAVEPOINT, SAVEPOINT};
use pietto_exec::_project::project_execution::{
    _description_context, CompiledOwner, ExecutionOutcome, ExecutionRequest,
    PostgresADBCDeploymentPremise, Verify, verify_postgres_adbc_deployment,
};
use pietto_exec::_project::project_execution_binding_verification::State;
use pietto_exec::_project::project_execution_binding_verification::atoms_eq;
use pietto_exec::_project::project_execution_postgres::OwnerError;
use pietto_exec::_project::project_execution_postgres_adbc_native::{CONTEXT_SQL, NativeReply};
use pietto_exec::_project::project_execution_source::RetainedSourceRequirement;
use pietto_exec::_project::project_postgres_source_assurance::{
    _relation_catalog, _relation_roots, CatalogNative, CatalogReply, QualifiedOwner,
    SourceQualification, lock_sources, qualify_sources, reads_once, scans_once, sql_of,
};
use pietto_exec::_project::project_postgres_source_assurance_verification::{
    CatalogPath, Closure, Fault, RootReads, VerifyError, verify_catalog,
};
use pietto_exec::_project::project_postgres_view_admission::{Choice, Holder, Named, Unsteady};
use pietto_exec::_project::project_premise_verification::{
    FailedPremise, PremiseOwner, PremiseSubject, stale_column,
};
use pietto_plan::_project::project_sql_emission_parameters::PyValue;
use pietto_plan::_project::project_sql_plan::Raised;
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
    let closure = verify_catalog(
        &[("public".to_owned(), "items".to_owned())],
        &[int(50000)],
        replies,
        context,
        &strings(&["public", "pg_catalog"]),
        Some(raw),
        &[],
        &[],
        &|| Ok(()),
        &mut None,
    );
    closure.map(|closure| closure.paths)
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
    let (path, oid, inherited, a, b, c, checked) = &paths[0];
    assert_eq!(checked, &["id"]);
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

/// The routes set the style of dates and leave the order of day and month as the server has it.
#[test]
fn each_order_of_day_and_month_is_a_context_of_the_route() {
    let (context, raw, replies) = catalog();
    for (style, admitted) in [
        ("ISO, MDY", true),
        ("ISO, DMY", true),
        ("ISO, YMD", true),
        ("German, DMY", false),
    ] {
        let mut context = context.clone();
        context[14] = text(style);
        let raw = native_rows(&raw, vec![context.clone()]);
        assert_eq!(
            verify(&replies, &context, &raw).is_ok(),
            admitted,
            "{style}"
        );
    }
}

/// The deadline and `cancel()` hold inside the check too: it asks before each relation.
#[test]
fn the_check_ends_with_the_attempt() {
    let (context, raw, replies) = catalog();
    let ended = Raised::new("ExecutionError", "EXECUTION_DEADLINE");
    let found = verify_catalog(
        &[("public".to_owned(), "items".to_owned())],
        &[int(50000)],
        &replies,
        &context,
        &strings(&["public", "pg_catalog"]),
        Some(&raw),
        &[],
        &[],
        &|| Err(ended.clone()),
        &mut None,
    );
    assert_eq!(found.err(), Some(VerifyError::Ended(ended)));
}

/// tests/test_execution_postgres_source_assurance.py::test_temporal_catalog_reply_cannot_be_an_unconsumed_native_extra
#[test]
fn test_column_types_reply_cannot_be_an_unconsumed_native_extra() {
    let (context, raw, mut replies) = catalog();
    replies.push(reply(
        "column_types",
        vec![int(50000)],
        vec![vec![
            text("id"),
            int(20),
            int(-1),
            text("bigint"),
            PyValue::None,
        ]],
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
        "nondeterministic",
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
                    &[],
                    &|| Ok(()),
                    &mut None,
                ),
                ["ExecutionError"]
            );
            continue;
        } else {
            let kind = match change {
                "custom_io" | "extension_io" => "function",
                "virtual" | "nondeterministic" => "attributes",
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
                "nondeterministic" => {
                    row[3] = int(60000);
                    let no = PyValue::Bool(false);
                    let mut collation = vec![int(60000), text("public"), text("ci"), text("i")];
                    collation.extend([no.clone(), int(-1), no]);
                    replies.push(reply("collation", vec![int(60000)], vec![collation]));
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
        let mut at = None;
        let raised = crate::forge::raised(verify_catalog(
            &[("public".to_owned(), "items".to_owned())],
            &[int(50000)],
            &replies,
            &context,
            &strings(&["public", "pg_catalog"]),
            Some(&raw),
            &[],
            &[],
            &|| Ok(()),
            &mut at,
        ));
        assert_eq!(raised.class, "ExecutionError", "{change}: {raised:?}");
        // The relation at fault, and its column where one is.
        let column = match change {
            "extra" | "native_reply" => None,
            "foreign_root" | "rls" => Some(None),
            _ => Some(Some("id".to_owned())),
        };
        let at = at.map(|at: Fault| (at.root, at.column));
        assert_eq!(at, column.map(|column| (0, column)), "{change}");
        if change == "nondeterministic" {
            assert!(format!("{raised:?}").contains("POSTGRES_SOURCE_COLLATION_MISMATCH"));
        }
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
    let mut with_date = verify(&replies, &context, &raw).expect("with a date column");
    assert_eq!(with_date[0].6.pop().as_deref(), Some("day"));
    let tagged = |paths: Vec<CatalogPath>| format!("{paths:?}");
    assert_eq!(
        tagged(with_date),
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

/// Under every `verify` a `pg_char` field and a `char(n)` column need each other and a Timestamp or
/// an Instant its own type, where the statement reads the column: neither its result nor a filter shows
/// that the type is another one. A column that it does not read is not compared.
#[test]
fn a_char_or_timestamp_field_that_is_read_needs_its_column() {
    let (text_source, contract, policy) = fixture("bag/postgres");
    let text_domain = r#"{"collation":"C","encoding":"UTF8","kind":"text","max_characters":64,"padding":"NO PAD"}"#;
    assert!(contract.contains(text_domain), "{contract}");
    for (storage, own) in [
        (r#"{"kind":"pg_text"}"#, None),
        (r#"{"kind":"pg_varchar","length":64}"#, None),
        (r#"{"kind":"pg_char","length":64}"#, Some(1042)),
        (
            r#"{"kind":"pg_timestamp","fractional_seconds":6}"#,
            Some(1114),
        ),
        (
            r#"{"kind":"pg_timestamptz","fractional_seconds":6}"#,
            Some(1184),
        ),
    ] {
        let (mut source, mut contract) = (
            text_source.clone(),
            contract.replace(r#"{"kind":"pg_text"}"#, storage),
        );
        if let Some((name, domain)) = match own {
            Some(1114) => Some(("Timestamp", r#"{"kind":"timestamp"}"#)),
            Some(1184) => Some(("Instant", r#"{"kind":"instant"}"#)),
            _ => None,
        } {
            source = source.replace("text: Text", &format!("text: {name}"));
            contract = contract.replace(text_domain, domain);
        }
        let artifact = artifact(&emission(&source, &contract, policy));
        let source = &artifact.fields().sources()[0];
        let column = &source.fields[2].column;
        let stale = |read: &[&String], columns: &[(String, ColumnType, String)]| {
            let read = read.iter().map(|column| (*column).clone()).collect();
            stale_column(source, &read, Verify::Trust, columns)
        };
        let of_column = |types: Option<(&str, &str)>| {
            let subject = PremiseSubject::Field(column.clone());
            let mut premise = FailedPremise::new(&source.namespace, &source.name, subject);
            premise.types =
                types.map(|(found, stated)| (found.to_owned(), Some(stated.to_owned())));
            premise
        };
        let stated = match storage {
            r#"{"kind":"pg_text"}"# => "pg_text",
            r#"{"kind":"pg_varchar","length":64}"# => "pg_varchar(64)",
            r#"{"kind":"pg_char","length":64}"# => "pg_char(64)",
            _ if own == Some(1184) => "pg_timestamptz(6)",
            _ => "pg_timestamp(6)",
        };
        for (oid, typmod) in [
            (25, -1),
            (1043, 68),
            (1042, 68),
            (1114, 6),
            (1114, 3),
            (1184, 6),
            (1184, 3),
        ] {
            let sql_type = ColumnType::Postgres {
                oid,
                typmod,
                namespace: "pg_catalog".to_owned(),
                enumeration: None,
            };
            let columns = [(column.clone(), sql_type, "the column's".to_owned())];
            let fits = match own {
                Some(time @ (1114 | 1184)) => (oid, typmod) == (time, 6),
                Some(own) => own == oid,
                None => oid != 1042,
            };
            let expected =
                (!fits).then(|| (of_column(Some(("the column's", stated))), "COLUMN_TYPE"));
            assert_eq!(stale(&[column], &columns), expected, "{storage} {oid}");
            assert_eq!(stale(&[], &columns), None, "{storage} {oid}");
        }
        let missing = Some((of_column(None), "COLUMN_MISSING"));
        assert_eq!(stale(&[column], &[]), missing, "{storage}");
        assert_eq!(stale(&[], &[]), None, "{storage}");
    }
}

/// Under every `verify` an `enum` that the statement reads has the labels of the contract, in the
/// order of the server: no row shows that `<` and an ORDER BY go by another one.
#[test]
fn an_enum_that_is_read_has_the_labels_of_the_contract() {
    let (source, contract, policy) = fixture("bag/postgres");
    let source = source.replace("text: Text", "text: Mood") + "\nenum Mood: sad, ok, happy\n";
    let text_domain = r#"{"collation":"C","encoding":"UTF8","kind":"text","max_characters":64,"padding":"NO PAD"}"#;
    let contract = contract
        .replace(
            text_domain,
            r#"{"kind":"enum","labels":["sad","ok","happy"]}"#,
        )
        .replace(
            r#"{"kind":"pg_text"}"#,
            r#"{"kind":"pg_enum","schema":"app","name":"mood"}"#,
        );
    let artifact = artifact(&emission(&source, &contract, policy));
    let source = &artifact.fields().sources()[0];
    let column = &source.fields[2].column;
    let stated = "sad, ok, happy";
    for (name, labels, expected) in [
        ("mood", stated, None),
        ("mood", "sad, happy, ok", Some(("ENUM_LABELS", stated))),
        (
            "mood",
            "sad, ok, happy, glad",
            Some(("ENUM_LABELS", stated)),
        ),
        ("mood", "sad, ok", Some(("ENUM_LABELS", stated))),
        (
            "feeling",
            stated,
            Some(("COLUMN_TYPE", "pg_enum(app.mood)")),
        ),
    ] {
        let sql_type = ColumnType::Postgres {
            oid: 60000,
            typmod: -1,
            namespace: "app".to_owned(),
            enumeration: Some(EnumType {
                schema: "app".to_owned(),
                name: name.to_owned(),
                labels: labels.split(", ").map(str::to_owned).collect(),
            }),
        };
        let columns = [(column.clone(), sql_type, "the column's".to_owned())];
        for verify in [Verify::Catalog, Verify::Data, Verify::Trust] {
            let expected = expected.map(|(label, stated)| {
                let subject = PremiseSubject::Field(column.clone());
                let mut premise = FailedPremise::new(&source.namespace, &source.name, subject);
                let found = match label {
                    "ENUM_LABELS" => labels,
                    _ => "the column's",
                };
                premise.types = Some((found.to_owned(), Some(stated.to_owned())));
                (premise, label)
            });
            let read = BTreeSet::from([column.clone()]);
            assert_eq!(stale_column(source, &read, verify, &columns), expected);
            assert_eq!(
                stale_column(source, &BTreeSet::new(), verify, &columns),
                None
            );
        }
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
    /// The sources of a recoverable save; none for any other attempt.
    requirements: Vec<Arc<RetainedSourceRequirement>>,
    failed: Option<FailedPremise>,
    /// What the owner ran of [`QualifiedOwner::admits`], which refuses a text with `refuses` in it.
    ran: Vec<String>,
    refuses: Option<&'static str>,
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
        &self.requirements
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
    fn admits(&mut self, sql: &str, undo: &[&str]) -> Result<bool, OwnerError> {
        self.ran.push(sql.to_owned());
        let refused = self.refuses.is_some_and(|name| sql.contains(name));
        if refused {
            self.ran.extend(undo.iter().map(|sql| (*sql).to_owned()));
        }
        Ok(!refused)
    }
    fn context_native(&self) -> Option<CatalogNative> {
        self.native.clone()
    }
    fn native_owned(&self, _native: &CatalogNative) -> bool {
        true
    }
}

impl PremiseOwner for Owner {
    type Error = OwnerError;
    const FAMILY: &'static str = "postgres";
    fn facts(&mut self, _: &RelationPremises) -> Result<RelationFacts, OwnerError> {
        unreachable!("never read by qualify_sources")
    }
    fn scan(
        &mut self,
        _: &dyn Fn(f64) -> Result<String, Raised>,
    ) -> Result<Vec<Vec<pietto_drivers::Value>>, OwnerError> {
        unreachable!("never read by qualify_sources")
    }
    fn fail(&mut self, premise: FailedPremise) {
        self.failed = Some(premise);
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
            verify: Verify::Trust,
        }))
    ))
}

/// The source `public`.`name`, whose contract names the role that reads it where `role` does.
fn bound(name: &str, role: Option<&str>) -> Arc<BoundSource> {
    let (source, contract, policy) = fixture("bag/postgres");
    let premise = role.map_or_else(String::new, |role| {
        format!(r#"{{"key":"row_security","scope":"source","value":"{role}"}},"#)
    });
    let contract = (contract.replace("phase66 source é", name))
        .replace(r#""premises":["#, &format!(r#""premises":[{premise}"#));
    let artifact = artifact(&emission(&source, &contract, policy));
    artifact.fields().sources()[0].clone()
}

/// A source of a recoverable save whose registry is the relation `namespace`.`name`.
fn requirement(namespace: &str, name: &str) -> Arc<RetainedSourceRequirement> {
    Arc::new(RetainedSourceRequirement {
        source: bound("items", None),
        provider: "p".to_owned(),
        version: "v".to_owned(),
        revision: "r".to_owned(),
        registry_namespace: namespace.to_owned(),
        registry_name: name.to_owned(),
        definition: "view".to_owned(),
        token_columns: vec!["id".to_owned()],
        role: "reader".to_owned(),
        provider_guarantee: "VERSION_CHANGES_WITH_CONTENT".to_owned(),
    })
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
        requirements: vec![],
        failed: None,
        ran: vec![],
        refuses: None,
    };
    assert_py_err!(
        qualify_sources(&mut owner),
        ["ExecutionError"],
        "RESOURCE_LIMIT"
    );
}

/// `source`, the replies for `public.items`, with `levels` relations below it, each the one child of
/// the last.
fn chained(source: &[CatalogReply], levels: i64) -> Vec<CatalogReply> {
    let (own, rest): (Vec<_>, Vec<_>) = (source.iter().cloned())
        .partition(|r| ["relation", "attributes", "rewrite"].contains(&r.kind.as_str()));
    let mut replies: Vec<_> = (rest.into_iter().filter(|r| r.kind != "children")).collect();
    for oid in 50000..=50000 + levels {
        for known in &own {
            let mut rows = known.rows.clone();
            if known.kind == "relation" {
                rows[0][0] = int(oid);
            }
            replies.push(reply(&known.kind, vec![int(oid)], rows));
        }
        let child = vec![int(oid + 1), int(1), PyValue::Bool(false)];
        let children = vec![child; usize::from(oid < 50000 + levels)];
        replies.push(reply("children", vec![int(oid)], children));
    }
    replies
}

/// A source may have 64 levels of relations below it. Both traversals refuse one more by the word
/// that they have for a cycle.
#[test]
fn a_relation_below_64_levels_is_refused_in_both_traversals() {
    let (context, raw, source) = catalog();
    let chain = |levels: i64| {
        let replies = chained(&source, levels);
        let mut owner = Owner {
            request: zero_source_request(&["public", "pg_catalog"]),
            context: context.clone(),
            replies: replies.clone(),
            qualification: None,
            native: Some(raw.clone()),
            requirements: vec![requirement("public", "items")],
            failed: None,
            ran: vec![],
            refuses: None,
        };
        (
            verify(&replies, &context, &raw),
            qualify_sources(&mut owner),
        )
    };
    let (verified, qualified) = chain(64);
    assert_eq!(verified.expect("verified").len(), 65);
    assert_eq!(qualified.expect("qualified").paths.len(), 65);
    let (verified, qualified) = chain(65);
    assert_py_err!(verified, ["ExecutionError"], "CYCLE_OR_DEPTH");
    assert_py_err!(qualified, ["ExecutionError"], "CYCLE_OR_DEPTH");
}

/// The type of the one column of `public.items`, as the check of a source reads it.
fn column_types(oid: i64) -> CatalogReply {
    let id = vec![text("id"), int(20), int(-1), text("bigint"), PyValue::None];
    reply("column_types", vec![int(oid)], vec![id])
}

/// `public`.`name` is the relation `oid`.
fn resolve(name: &str, oid: i64) -> CatalogReply {
    reply(
        "resolve",
        vec![text("public"), text(name)],
        vec![vec![int(oid)]],
    )
}

/// The verdict of a relation that another source led to before holds, with the levels below it,
/// whichever of the two has a role in the contract: no table below has row security.
#[test]
fn levels_that_another_source_led_to_do_not_count_again() {
    let (context, raw, source) = catalog();
    let mut replies = chained(&source, 79);
    for known in &mut replies {
        if known.kind == "relation" && atoms_eq(&known.arguments, &[int(50040)]) {
            let mut rows = known.rows.clone();
            rows[0][2] = text("lower");
            *known = reply("relation", vec![int(50040)], rows);
        }
    }
    replies.extend([
        resolve("lower", 50040),
        column_types(50040),
        column_types(50000),
    ]);
    let roots = ["lower", "items"].map(|name| ("public".to_owned(), name.to_owned()));
    let id = || BTreeSet::from(["id".to_owned()]);
    let role = Some("reader");
    for roles in [[None, None], [role, None], [None, role], [role, role]] {
        let verified = verify_catalog(
            &roots,
            &[int(50040), int(50000)],
            &replies,
            &context,
            &strings(&["public", "pg_catalog"]),
            Some(&raw),
            &[bound("lower", roles[0]), bound("items", roles[1])],
            &[id(), id()],
            &|| Ok(()),
            &mut None,
        );
        assert_eq!(verified.err(), None, "{roles:?}");
    }
}

/// The contract names a role for a source and none for its registry: the same role reads both.
#[test]
fn the_role_of_a_source_reads_its_registry_too() {
    let (context, raw, mut replies) = catalog();
    // `public.secured` is a copy of `public.items` with row security, which the role reads past.
    for known in replies.clone() {
        if atoms_eq(&known.arguments, &[int(50000)]) {
            let mut rows = known.rows.clone();
            if known.kind == "relation" {
                rows[0][0] = int(50001);
                rows[0][2] = text("secured");
                rows[0][6] = PyValue::Bool(true);
            }
            replies.push(reply(&known.kind, vec![int(50001)], rows));
        }
    }
    let active = vec![vec![PyValue::Bool(false)]];
    replies.extend([
        resolve("secured", 50001),
        reply("row_security", vec![int(50001), int(10)], active),
        column_types(50000),
    ]);
    let roots = ["items", "secured"].map(|name| ("public".to_owned(), name.to_owned()));
    let mut at = None;
    let mut read = |role| {
        verify_catalog(
            &roots,
            &[int(50000), int(50001)],
            &replies,
            &context,
            &strings(&["public", "pg_catalog"]),
            Some(&raw),
            &[bound("items", role)],
            &[BTreeSet::from(["id".to_owned()])],
            &|| Ok(()),
            &mut at,
        )
    };
    let secured = read(Some("reader")).expect("qualified").row_security;
    let secured: Vec<_> = (secured.iter().map(|s| (&*s.relation.1, s.active))).collect();
    assert_eq!(secured, [("secured", false)]);
    assert_py_err!(read(None), ["ExecutionError"], "RLS_NOT_QUALIFIED");
    assert_eq!(at.map(|at: Fault| at.root), Some(1));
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
    let found = verify_catalog(
        &[],
        &[],
        &roles,
        &context,
        &catalog_only,
        Some(&raw),
        &[],
        &[],
        &|| Ok(()),
        &mut None,
    );
    assert!(found.expect("qualified").paths.is_empty());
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
            verify_catalog(
                &[],
                &[],
                &roles,
                &other,
                &catalog_only,
                Some(&native),
                &[],
                &[],
                &|| Ok(()),
                &mut None
            ),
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
        requirements: vec![],
        failed: None,
        ran: vec![],
        refuses: None,
    };
    assert_py_err!(
        qualify_sources(&mut owner),
        ["ExecutionError"],
        "POSTGRES_ADBC_DEPLOYMENT_PREMISE_SCOPE"
    );
}

/// A view that may choose its rows is read once in a statement, wherever the statement names it, and
/// never by the pages of a recoverable save, which also refuse one whose calls another transaction
/// may answer otherwise.
#[test]
fn a_view_that_may_choose_its_rows_is_read_once() {
    let view = |name: &str| ("app".to_owned(), name.to_owned());
    let holder = |name: &str| Holder {
        relation: view(name),
        ..Holder::default()
    };
    let limit = (holder("inner"), Named::Word("LIMIT".to_owned()));
    let number = (holder("v"), Named::Function(3100));
    let now = (holder("v"), Named::Function(1299));
    let request = zero_source_request(&["pg_catalog"]);
    let requirement = requirement("app", "registry");
    let name =
        |oid: i64, name: &str| reply("function_name", vec![int(oid)], vec![vec![text(name)]]);
    let serial = std::cell::Cell::new("0");
    let choice = |relation, unsteady: &Unsteady, copied| Choice {
        relation,
        unsteady: unsteady.clone(),
        copied,
        twice: false,
        split: false,
        shared: false,
    };
    let owner_of = |reads: Vec<(&str, RootReads)>, pages: bool| {
        let (roots, reads): (Vec<_>, Vec<_>) =
            reads.into_iter().map(|(root, r)| (view(root), r)).unzip();
        let closure = Closure {
            roots: reads,
            ..Closure::default()
        };
        let record = SourceQualification::new(1, request.clone(), vec![], roots, vec![], closure);
        Owner {
            request: request.clone(),
            context: vec![],
            replies: vec![
                name(3100, "row_number()"),
                name(1299, "now()"),
                reply("serial", vec![], vec![vec![text(serial.get())]]),
            ],
            qualification: Some(Arc::new(record)),
            native: None,
            requirements: vec![requirement.clone(); usize::from(pages)],
            failed: None,
            ran: vec![],
            refuses: None,
        }
    };
    let owner = |unsteady: Option<Unsteady>, later: Option<Unsteady>, pages: bool| {
        let unsteady = unsteady.iter().map(|of| choice(1, of, false)).collect();
        let reads = RootReads {
            unsteady,
            later,
            ..RootReads::default()
        };
        owner_of(vec![("v", reads)], pages)
    };
    let twice = "SELECT 1 FROM \"app\".\"v\" AS \"a\" INNER JOIN \"app\".\"v\" AS \"b\" ON TRUE";
    // An alias and a column of the view's names, another view, and the name in a text.
    let once = "SELECT \"app\".\"v\" FROM \"app\".\"v\" AS \"app\" INNER JOIN \"app\".\"v2\" AS \"w\" ON TRUE";
    let said = |mut owner: Owner, sql: &str| {
        let read = reads_once(&mut owner, sql.as_bytes());
        let label = read
            .err()
            .map(|error| crate::forge::raised(Err::<(), _>(error)).message);
        let view = owner.failed.and_then(|premise| premise.view);
        let (function, text) = view.map_or((None, None), |v| (v.function, v.explanation));
        (label, function, text.unwrap_or_default())
    };
    let refused = Some("POSTGRES_SOURCE_VIEW_READ_TWICE".to_owned());
    let none = (None, None, String::new());
    assert_eq!(said(owner(None, None, false), twice), none);
    assert_eq!(said(owner(None, Some(now.clone()), false), twice), none);
    assert_eq!(said(owner(Some(limit.clone()), None, false), once), none);
    let (label, _, text) = said(owner(Some(limit.clone()), None, false), twice);
    assert_eq!(label, refused);
    assert!(text.contains("reads app.v twice, and the LIMIT of view app.inner may choose"));
    let (label, _, text) = said(owner(Some(number.clone()), None, false), twice);
    assert_eq!(label, refused);
    assert!(text.contains("its row_number() may give other values each time"));
    // PostgreSQL copies a subquery of an expression, or plans it in two ways, unless it stores what
    // the subquery reads.
    let inside = |of: &str| format!("SELECT 1 FROM \"app\".\"w\" AS \"s0\" WHERE EXISTS ({of})");
    let (label, _, text) = said(
        owner(Some(limit.clone()), None, false),
        &inside("SELECT 1 FROM \"app\".\"v\" AS \"e0\""),
    );
    assert_eq!(label, refused);
    assert!(text.starts_with("the statement reads app.v in a subquery (`any`"));
    let stored = "WITH \"p0\" AS (SELECT 1 FROM \"app\".\"v\" AS \"s0\") SELECT 1 FROM \"p0\" AS \"t0\" WHERE EXISTS (SELECT 1 FROM \"p0\" AS \"e0\")";
    assert_eq!(said(owner(Some(limit.clone()), None, false), stored), none);
    // It computes an output that is a subquery wherever the output is named.
    let output = vec![choice(1, &limit, false), choice(2, &number, true)];
    let output = RootReads {
        unsteady: output,
        ..RootReads::default()
    };
    let (label, _, text) = said(owner_of(vec![("v", output)], false), once);
    assert_eq!(label, refused);
    assert!(text.starts_with("PostgreSQL may run a subquery of view app.v more than once"));
    assert!(
        text.contains("and its row_number() may give other values each time"),
        "{text}"
    );
    // Two sources over one view, and not over two.
    let over = |relation| RootReads {
        unsteady: vec![choice(relation, &limit, false)],
        ..RootReads::default()
    };
    let both = "SELECT 1 FROM \"app\".\"v\" AS \"a\" CROSS JOIN \"app\".\"inner\" AS \"b\"";
    let (label, _, text) = said(
        owner_of(vec![("v", over(1)), ("inner", over(1))], false),
        both,
    );
    assert_eq!(label, refused);
    assert_eq!(
        text,
        "the statement reads app.inner through app.v and itself, and its LIMIT may choose other rows each time: store the rows of app.inner in a table or a materialized view, and read that"
    );
    for reads in [
        vec![("v", over(1)), ("inner", over(2))],
        vec![("v", over(1)), ("u", over(1))],
    ] {
        assert_eq!(said(owner_of(reads, false), both), none);
    }
    // Beside another relation the statement runs without parallel workers, and not where the
    // setting does not hold. The view alone needs none.
    serial.set("2");
    let (label, ..) = said(owner(Some(limit.clone()), None, false), once);
    assert_eq!(label.as_deref(), Some("EXECUTION_CONTEXT"));
    let view_of = |tail: &str| format!("SELECT 1 FROM \"app\".\"v\" AS \"s0\"{tail}");
    let chain = format!(
        "WITH \"p0\" AS ({}) SELECT 1 FROM (SELECT 1 FROM \"p0\") AS \"t0\"",
        view_of("")
    );
    for alone in [view_of(""), view_of(" WHERE (\"s0\".\"id\" > 1)"), chain] {
        assert_eq!(
            said(owner(Some(limit.clone()), None, false), &alone),
            none,
            "{alone}"
        );
    }
    for beside in [
        " WHERE EXISTS (SELECT 1 FROM \"app\".\"w\" AS \"e0\")",
        " WHERE (\"s0\".\"id\" IN (SELECT 1 FROM \"app\".\"w\" AS \"e0\"))",
        " CROSS JOIN \"app\".\"w\" AS \"m1\"",
    ] {
        let (label, ..) = said(owner(Some(limit.clone()), None, false), &view_of(beside));
        assert_eq!(label.as_deref(), Some("EXECUTION_CONTEXT"), "{beside}");
        assert_eq!(
            said(owner(None, None, false), &view_of(beside)),
            none,
            "{beside}"
        );
    }
    // Alone too, where the view or the policy computes the choice in a subquery of its own.
    let shared = |split, parted| {
        let choice = Choice {
            split,
            shared: true,
            ..choice(1, &limit, false)
        };
        let reads = RootReads {
            unsteady: vec![choice],
            parted,
            ..RootReads::default()
        };
        said(owner_of(vec![("v", reads)], false), &view_of(""))
    };
    let (label, ..) = shared(false, true);
    assert_eq!(label.as_deref(), Some("EXECUTION_CONTEXT"));
    serial.set("0");
    assert_eq!(shared(false, true), none);
    // The partitions of one table take one plan each of an EXISTS.
    assert_eq!(shared(true, false), none);
    let (label, _, text) = shared(true, true);
    assert_eq!(label, refused);
    assert!(text.contains("by two plans, and the LIMIT of view app.inner may choose"));
    // The scan of a premise before the statement.
    let mut scanned = owner(Some(limit.clone()), Some(now.clone()), false);
    assert_eq!(scans_once(&mut scanned, &view("w")), Ok(()));
    let error = scans_once(&mut scanned, &view("v")).expect_err("another read");
    assert_eq!(
        Some(crate::forge::raised(Err::<(), _>(error)).message),
        refused
    );
    let text = scanned.failed.and_then(|premise| premise.view?.explanation);
    assert!(text.is_some_and(|text| text.starts_with("verify=\"data\" reads app.v before")));
    let mut steady = owner(None, Some(now.clone()), false);
    assert_eq!(scans_once(&mut steady, &view("v")), Ok(()));
    // A recoverable save.
    let (label, _, text) = said(owner(Some(limit), None, true), once);
    assert_eq!(label, refused);
    assert!(text.starts_with("each page of a recoverable save reads app.v again"));
    let (label, function, text) = said(owner(None, Some(now), true), once);
    assert_eq!(
        label.as_deref(),
        Some("POSTGRES_SOURCE_CALLABLE_NOT_QUALIFIED")
    );
    assert_eq!(function.as_deref(), Some("now()"));
    assert!(text.contains("when recover() reads the view again"));
    assert_eq!(said(owner(None, None, true), once), none);
}

/// PostgreSQL refuses LOCK TABLE over all of the sources where one is a materialized view or a table
/// that the role reads in part. The others keep their locks, which come before the snapshot.
#[test]
fn each_source_that_can_be_locked_is_locked_before_the_snapshot() {
    let ran = |names: &[&str], refuses| {
        let mut owner = Owner {
            request: zero_source_request(&["pg_catalog"]),
            context: vec![],
            replies: vec![],
            qualification: None,
            native: None,
            requirements: names.iter().map(|name| requirement("app", name)).collect(),
            failed: None,
            ran: vec![],
            refuses,
        };
        (lock_sources(&mut owner, "BEGIN"), owner.ran)
    };
    let lock = |names: &str| format!("LOCK TABLE {names} IN ACCESS SHARE MODE");
    let (v, mv) = ("\"app\".\"v\"", "\"app\".\"mv\"");
    let both = lock(&format!("{v}, {mv}"));
    assert_eq!(ran(&["v", "mv"], None), (Ok(true), vec![both.clone()]));
    let sent = vec![
        both,
        "ROLLBACK".to_owned(),
        "BEGIN".to_owned(),
        SAVEPOINT.to_owned(),
        lock(v),
        SAVEPOINT.to_owned(),
        lock(mv),
        ROLLBACK_TO_SAVEPOINT.to_owned(),
    ];
    assert_eq!(ran(&["v", "mv"], Some("\"mv\"")), (Ok(false), sent));
    // One source alone has nothing to lock beside it.
    let sent = vec![lock(mv), "ROLLBACK".to_owned(), "BEGIN".to_owned()];
    assert_eq!(ran(&["mv"], Some("\"mv\"")), (Ok(false), sent));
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
            requirements: vec![],
            failed: None,
            ran: vec![],
            refuses: None,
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
