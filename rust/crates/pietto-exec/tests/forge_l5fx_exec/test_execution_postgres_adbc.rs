//! `tests/test_execution_postgres_adbc.py` (base `c32efdd`): the S09 route's premise, its
//! compiled entry and its ambient refusal, forged before acceptance.

use std::sync::Arc;

use pietto_compiled::_project::project_compiled_build::build_compiled;
use pietto_compiled::ports::DescriptionCheckImpl;
use pietto_exec::_project::project_execution::{
    AMBIENT_TLS, CompiledExecution, ExecutionLimits, PostgresAccess, prepare_compiled_execution,
    prepare_execution,
};
use pietto_exec::_project::project_execution_postgres_adbc::PostgresADBCExecution;
use pietto_exec::_project::project_execution_postgres_adbc_native::{
    DRIVER_LIBRARY, connect, connection_uri,
};
use pietto_exec::_project::project_execution_template::{bind_values, prepare_compiled_template};
use pietto_exec::ports::ExecArtifactPortImpl;
use pietto_exec::py::{ArtifactFields, PostgresAccessOrMySQLAccess as Access};

use crate::forge::{
    CHILD, adbc_premise, artifact, child, fixture_outcome, pg, pg_premise, supported,
};

fn access() -> Arc<PostgresAccess> {
    Arc::new(pg("phase66", "not-a-live-secret"))
}

/// `prepare_execution(artifact, a, route="postgres_adbc", postgres_adbc_deployment=premise)`.
fn prepare_adbc(
    artifact: &pietto_exec::py::EmissionArtifactOrCompiledEmissionArtifact,
    a: &Arc<PostgresAccess>,
    premise: pietto_exec::_project::project_execution::PostgresADBCDeploymentPremise,
) -> Result<
    Arc<pietto_exec::_project::project_execution::ExecutionRequest>,
    pietto_plan::_project::project_sql_plan::Raised,
> {
    prepare_execution(
        artifact,
        Access::PostgresAccess(a.clone()),
        Arc::new(ExecutionLimits::default()),
        "stable",
        None,
        None,
        None,
        None,
        "postgres_adbc",
        Some(Arc::new(premise)),
        None,
    )
}

/// tests/test_execution_postgres_adbc.py::test_a_parameterized_template_is_refused_before_any_connection
#[test]
fn test_a_parameterized_template_is_refused_before_any_connection() {
    let artifact = artifact(&fixture_outcome("parameterized/postgres"));
    let a = access();
    let premise = adbc_premise(&a, &artifact, &["public", "pg_catalog"]);
    assert_py_err!(
        prepare_adbc(&artifact, &a, premise),
        ["ExecutionError"],
        "EXECUTION_PRODUCER_NOT_DELIVERED"
    );
}

/// tests/test_execution_postgres_adbc.py::test_compiled_adbc_uses_its_fresh_route_bound_premise
#[test]
fn test_compiled_adbc_uses_its_fresh_route_bound_premise() {
    let artifact = artifact(&fixture_outcome("bag/postgres"));
    let ArtifactFields::Project(base) = artifact.fields() else {
        panic!("a live artifact")
    };
    let root = build_compiled(
        &base.arena,
        base,
        None,
        None,
        &ExecArtifactPortImpl,
        supported(),
        Arc::new(DescriptionCheckImpl(ExecArtifactPortImpl)),
    )
    .unwrap_or_else(|_| panic!("build_compiled"))
    .root;
    let template = prepare_compiled_template(&root, &supported()).expect("template");
    // The preserve-literals bag has no literal slot, so its values are the empty tuple.
    assert!(template.slots.is_empty());
    let binding = bind_values(&template, &[], None).expect("binding");
    let a = access();
    let compiled = |route: &str, adbc, rows| {
        prepare_compiled_execution(
            &binding,
            Access::PostgresAccess(a.clone()),
            route,
            Arc::new(ExecutionLimits::default()),
            "stable",
            rows,
            adbc,
            None,
            true,
            &supported(),
        )
    };
    let premise = Arc::new(adbc_premise(
        &a,
        &binding.artifact,
        &["public", "pg_catalog"],
    ));
    let Ok(CompiledExecution::Plain(request)) =
        compiled("postgres_adbc", Some(premise.clone()), None)
    else {
        panic!("an ExecutionRequest")
    };
    assert_eq!(request.route, "postgres_adbc");
    assert!(Arc::ptr_eq(
        request.postgres_adbc_deployment.as_ref().expect("premise"),
        &premise
    ));
    assert!(request.postgres_deployment.is_none());
    assert_py_err!(
        compiled("postgres_adbc", None, None),
        ["ExecutionError"],
        "POSTGRES_ADBC_DEPLOYMENT_PREMISE_REQUIRED"
    );
    let rows = Arc::new(pg_premise(
        &a,
        &binding.artifact,
        &["public", "pg_catalog"],
        "postgres_rows",
    ));
    let Ok(CompiledExecution::Plain(row_request)) =
        compiled("postgres_rows", None, Some(rows.clone()))
    else {
        panic!("an ExecutionRequest")
    };
    assert!(Arc::ptr_eq(
        row_request.postgres_deployment.as_ref().expect("premise"),
        &rows
    ));
}

/// tests/test_execution_postgres_adbc.py::test_premise_is_exact_not_ambient
///
/// `mutable` (a list for the schemas tuple) is type-enforced: `schemas: Vec<String>` inside an
/// `Arc<PostgresADBCDeploymentPremise>` cannot change after construction.
#[test]
fn test_premise_is_exact_not_ambient() {
    let artifact = artifact(&fixture_outcome("bag/postgres"));
    let a = access();
    let p = || adbc_premise(&a, &artifact, &["public", "pg_catalog"]);
    for change in ["access", "roots", "schemas", "route", "basis"] {
        let forged = match change {
            "access" => replace!(p(), access = access()),
            "roots" => replace!(p(), sources = Vec::new()),
            "schemas" => replace!(p(), schemas = vec!["elsewhere".to_owned()]),
            "route" => replace!(p(), route = "postgres_rows".to_owned()),
            _ => replace!(p(), basis = "VERIFIED".to_owned()),
        };
        assert_py_err!(
            prepare_adbc(&artifact, &a, forged),
            ["ExecutionError"],
            "PREMISE_SCOPE"
        );
    }
    prepare_adbc(&artifact, &a, p()).expect("the exact premise");
}

/// tests/test_execution_postgres_adbc.py::test_adbc_refuses_shared_tls_ambient_before_driver_loads
///
/// Each name runs in a child process of this test binary (the environment is process-wide);
/// the driver lookup panics if reached. The control child without the name reaches it.
#[test]
fn test_adbc_refuses_shared_tls_ambient_before_driver_loads() {
    if let Ok(expected) = std::env::var(CHILD) {
        let _ = DRIVER_LIBRARY.set(|| panic!("ADBC driver loaded despite a refused ambient input"));
        let artifact = artifact(&fixture_outcome("bag/postgres"));
        let a = access();
        let request = prepare_adbc(
            &artifact,
            &a,
            adbc_premise(&a, &artifact, &["public", "pg_catalog"]),
        )
        .expect("accepted");
        let mut owner = PostgresADBCExecution::new(CompiledExecution::Plain(request))
            .unwrap_or_else(|_| panic!("an owner"));
        let raised = assert_py_err!(
            connect(&mut owner),
            ["ExecutionError"],
            "^EXECUTION_AMBIENT_CONNECTION_PROFILE$"
        );
        assert_eq!(expected, "refused", "{raised:?}");
        return;
    }
    let path = "forge_l5fx_exec::test_execution_postgres_adbc::test_adbc_refuses_shared_tls_ambient_before_driver_loads";
    let run = |name: Option<&str>| match name {
        Some(name) => child(path, "refused", &[(name, "set")]),
        None => child(path, "control", &[]),
    };
    for name in AMBIENT_TLS {
        let output = run(Some(name));
        assert!(
            output.status.success(),
            "{name}: {}",
            String::from_utf8_lossy(&output.stderr)
        );
    }
    let control = run(None);
    assert!(!control.status.success());
    let text = String::from_utf8_lossy(&control.stdout) + String::from_utf8_lossy(&control.stderr);
    assert!(text.contains("ADBC driver loaded"), "{text}");
}

/// Windows has no null character device to name in libpq's file options (`connection_uri`): there
/// `connect` refuses `EXECUTION_AMBIENT_CONNECTION_PROFILE` after the ambient check and the driver
/// lookup, before the driver opens a database. It runs in a child process with no environment (a
/// hosted runner sets `PG*` variables, which the ambient check refuses first), and the child's
/// lookup records that it was reached and answers a library that is never opened.
#[cfg(windows)]
#[test]
fn test_windows_refuses_the_route_at_the_null_device() {
    use std::sync::atomic::{AtomicBool, Ordering};
    static LOOKED_UP: AtomicBool = AtomicBool::new(false);
    if std::env::var(CHILD).is_ok() {
        DRIVER_LIBRARY
            .set(|| {
                LOOKED_UP.store(true, Ordering::SeqCst);
                Ok(std::path::PathBuf::from("pietto-never-opened.dll"))
            })
            .expect("the child's only lookup");
        let artifact = artifact(&fixture_outcome("bag/postgres"));
        let a = access();
        let request = prepare_adbc(
            &artifact,
            &a,
            adbc_premise(&a, &artifact, &["public", "pg_catalog"]),
        )
        .expect("accepted");
        let mut owner = PostgresADBCExecution::new(CompiledExecution::Plain(request))
            .unwrap_or_else(|_| panic!("an owner"));
        assert_py_err!(
            connect(&mut owner),
            ["ExecutionError"],
            "^EXECUTION_AMBIENT_CONNECTION_PROFILE$"
        );
        assert!(
            LOOKED_UP.load(Ordering::SeqCst),
            "refused before the driver lookup"
        );
        return;
    }
    let path = "forge_l5fx_exec::test_execution_postgres_adbc::test_windows_refuses_the_route_at_the_null_device";
    let output = child(path, "windows", &[]);
    let stdout = String::from_utf8_lossy(&output.stdout);
    assert!(
        output.status.success() && stdout.contains("1 passed"),
        "{stdout}{}",
        String::from_utf8_lossy(&output.stderr)
    );
}

/// tests/test_execution_postgres_adbc.py::test_explicit_tls_files_cannot_fall_back_to_user_home
///
/// The URI `connect` hands the driver (`connection_uri`, the part of `connect` after the ambient and
/// null-device checks): the Python fake driver modules, `_stream_reader` and the importlib
/// monkeypatches have no Rust counterpart (the driver library is loaded by path).
#[test]
fn test_explicit_tls_files_cannot_fall_back_to_user_home() {
    fn unquote(text: &str) -> String {
        let bytes = text.as_bytes();
        let (mut out, mut i) = (Vec::new(), 0);
        while i < bytes.len() {
            if bytes[i] == b'%' {
                out.push(u8::from_str_radix(&text[i + 1..i + 3], 16).expect("hex"));
                i += 3;
            } else {
                out.push(bytes[i]);
                i += 1;
            }
        }
        String::from_utf8(out).expect("UTF-8")
    }
    for (sslmode, ca_file) in [
        ("require", None),
        ("disable", None),
        ("require", Some("/srv/ca.pem")),
    ] {
        let before: Vec<_> = std::env::vars_os().collect();
        let a = replace!(
            pg("phase66", "not-a-live-secret"),
            sslmode = sslmode.to_owned(),
            ca_file = ca_file.map(str::to_owned)
        );
        let uri = connection_uri(&a, "10");
        let query = uri.strip_prefix("postgresql:///?").expect("a query");
        let options: Vec<(String, String)> = (query.split('&'))
            .map(|pair| {
                let (k, v) = pair.split_once('=').expect("key=value");
                (unquote(k), unquote(v))
            })
            .collect();
        let option = |key: &str| -> Vec<&str> {
            (options.iter())
                .filter(|(k, _)| k == key)
                .map(|(_, v)| v.as_str())
                .collect()
        };
        // A caller CA replaces only the CA file and turns on verify-full.
        let mode = if ca_file.is_none() {
            sslmode
        } else {
            "verify-full"
        };
        assert_eq!(option("sslmode"), [mode]);
        assert_eq!(option("sslcertmode"), ["disable"]);
        assert_eq!(option("require_auth"), ["scram-sha-256"]);
        let binding = if sslmode == "require" {
            "require"
        } else {
            "disable"
        };
        assert_eq!(option("channel_binding"), [binding]);
        let mut files = vec!["sslrootcert", "sslcrl", "sslcert", "sslkey"];
        if let Some(ca) = ca_file {
            assert_eq!(option("sslrootcert"), [ca]);
            files.retain(|f| *f != "sslrootcert");
        }
        for key in files {
            let [path] = option(key)[..] else {
                panic!("{key}: one value")
            };
            assert!(path.starts_with("/dev/null/"), "{key}: {path}");
            // Windows has no null character device; there `connect` refuses before any driver
            // reads these options (`EXECUTION_AMBIENT_CONNECTION_PROFILE`).
            #[cfg(unix)]
            {
                let error = std::fs::metadata(path).expect_err("no file under the null device");
                assert_eq!(error.kind(), std::io::ErrorKind::NotADirectory, "{key}");
            }
        }
        assert_eq!(std::env::vars_os().collect::<Vec<_>>(), before);
    }
}
