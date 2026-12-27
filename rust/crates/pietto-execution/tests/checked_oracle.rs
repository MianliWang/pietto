//! `_saved._checked_request` and `_collection_entry` against the oracle: the request checks
//! save, save_recoverable, recover and relay_live share past their argument checks, over the
//! exec baseline's compiled postgres and mysql queries. `tools/execution/dump_checked.py` wrote
//! `tests/fixtures/checked.vectors` (or `PIETTO_CHECKED_VECTORS`); the inputs are read from the
//! exec baseline (`tests/fixtures/projects`). A case that reaches pietto-exec's guarded or refined
//! preparation and panics is counted as waiting, and a waiting case fails the test.
#![cfg(unix)]
#![allow(clippy::arc_with_non_send_sync)] // the public classes hold caller values (Python objects)

#[path = "common/projects.rs"]
mod projects;
#[path = "common/words.rs"]
mod words;

use std::sync::Arc;

use pietto_exec::py::PostgresAccessOrMySQLAccess as Access;
use pietto_execution::execution::_access::{
    ExecutionLimits, MySQLAccess, MySQLDeploymentPremise, PostgresAccess, PostgresDeploymentPremise,
};
use pietto_execution::execution::_errors::Failure;
use pietto_execution::execution::_workspace::WorkspaceRef;
use pietto_execution::execution::{_query, _saved};
use pietto_execution::py::{Instance, Scalar, Value};
use pietto_project_base::_project::project_compiled_schema::{VERSIONS, Value as CompiledValue};
use pietto_project_core::ports::{DecimalValue, PyValue};
use pyvalue::json::{Key, Value as Json};
use pyvalue::{PyInt, PyStr};

thread_local! {
    /// Set while a case of `checked_requests_` runs under `catch_unwind`: that panic is counted
    /// as waiting, so it alone is not printed.
    static WAITING: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

fn get<'a>(json: &'a Json, key: &str) -> &'a Json {
    let Json::Object(items) = json else {
        panic!("not an object")
    };
    (items.iter())
        .find(|(k, _)| matches!(k, Key::Str(s) if s.as_str() == Some(key)))
        .map(|(_, v)| v)
        .unwrap_or_else(|| panic!("no key {key}"))
}

fn text(json: &Json) -> String {
    match json {
        Json::Str(s) => s.as_str().expect("text").to_owned(),
        other => panic!("not a str: {other:?}"),
    }
}

fn items(json: &Json) -> &[Json] {
    match json {
        Json::Array(items) => items,
        other => panic!("not a list: {other:?}"),
    }
}

/// The project as the oracle named it, relative to the input directory it ran in: joined here
/// rather than set as the process's working directory, so the two tests run side by side.
fn project(input: &std::path::Path, args: &Json) -> Value {
    let root = input.join(text(get(args, "project")));
    Value::Str(PyStr::from(root.to_str().expect("a UTF-8 fixture path")))
}

fn s(text: &str) -> Json {
    Json::Str(PyStr::from(text))
}

fn opt(text: Option<&str>) -> Json {
    text.map_or(Json::Null, s)
}

fn int(n: i64) -> Json {
    Json::Int(PyInt::from(n))
}

fn tagged(tag: &str, value: Json) -> Json {
    Json::Object(vec![(Key::Str(PyStr::from(tag)), value)])
}

/// `dump_checked.enc`'s value.
fn decode(json: &Json) -> Value {
    let Json::Object(fields) = json else {
        assert!(matches!(json, Json::Null), "value {json:?}");
        return Value::None;
    };
    let (Key::Str(tag), body) = &fields[0] else {
        panic!("tag")
    };
    match tag.as_str().expect("tag") {
        "bool" => Value::Bool(matches!(body, Json::Bool(true))),
        "int" => Value::Int(PyInt::parse(&PyStr::from(text(body).as_str())).expect("int")),
        "float" => Value::Float(text(body).parse().expect("float")),
        "str" => match body {
            Json::Str(s) => Value::Str(s.clone()),
            _ => panic!("str"),
        },
        "bytes" => {
            let hex = text(body);
            Value::Bytes(
                (0..hex.len())
                    .step_by(2)
                    .map(|i| u8::from_str_radix(&hex[i..i + 2], 16).expect("hex"))
                    .collect(),
            )
        }
        "tuple" => Value::Tuple(items(body).iter().map(decode).collect()),
        "dict" => Value::Dict(
            (items(body).iter())
                .map(|pair| (decode(&items(pair)[0]), decode(&items(pair)[1])))
                .collect(),
        ),
        "decimal" => {
            let parts = items(body);
            Value::Scalar(Scalar {
                value: PyValue::Decimal(DecimalValue::Finite(
                    pyvalue::decimal::PyDecimal::from_literal(&text(&parts[0])).expect("decimal"),
                )),
                type_name: "Decimal".to_owned(),
                repr: text(&parts[1]),
            })
        }
        "other" => {
            let parts = items(body);
            Value::Other {
                type_name: text(&parts[0]),
                repr: text(&parts[1]),
            }
        }
        other => panic!("tag {other}"),
    }
}

/// `dump_checked.enc` of a value `_checked_request` returns.
fn encode(value: &Value) -> Json {
    match value {
        Value::None => Json::Null,
        Value::Bool(b) => tagged("bool", Json::Bool(*b)),
        Value::Int(n) => tagged("int", s(&n.decimal_unlimited())),
        Value::Float(x) => tagged("float", s(&pyvalue::float::repr(*x))),
        Value::Str(text) => tagged("str", Json::Str(text.clone())),
        Value::Bytes(bytes) => tagged(
            "bytes",
            s(&bytes.iter().map(|b| format!("{b:02x}")).collect::<String>()),
        ),
        Value::Tuple(items) => tagged("tuple", Json::Array(items.iter().map(encode).collect())),
        Value::Dict(pairs) => tagged(
            "dict",
            Json::Array(
                (pairs.iter())
                    .map(|(k, v)| Json::Array(vec![encode(k), encode(v)]))
                    .collect(),
            ),
        ),
        Value::Scalar(scalar) => encode_py(&scalar.value),
        other => tagged("other", Json::Array(vec![s(other.type_name()), Json::Null])),
    }
}

/// `dump_checked.enc` of a binding's or the supplied value.
fn encode_py(value: &PyValue) -> Json {
    match value {
        PyValue::None => Json::Null,
        PyValue::Bool(b) => tagged("bool", Json::Bool(*b)),
        PyValue::Int(n) => tagged("int", s(&n.decimal_unlimited())),
        PyValue::Float(x) => tagged("float", s(&pyvalue::float::repr(*x))),
        PyValue::Str(text) => tagged("str", Json::Str(text.clone())),
        PyValue::Decimal(DecimalValue::Finite(d)) => {
            let text = d.to_sci_string();
            tagged(
                "decimal",
                Json::Array(vec![s(&text), s(&format!("Decimal('{text}')"))]),
            )
        }
        _ => tagged("other", Json::Null),
    }
}

fn rejected(f: &Failure) -> Json {
    Json::Array(vec![
        s("rejected"),
        s(&f.code),
        s(&f.category),
        opt(f.detail.as_deref()),
        opt(f.phase.as_deref()),
        opt(f.sqlstate.as_deref()),
        opt(f.cause.as_deref()),
    ])
}

fn object(instance: Instance) -> Value {
    Value::Object(instance)
}

/// The public inputs of one case, as `dump_checked.outcome` builds them.
fn request(json: &Json) -> [Value; 7] {
    let access = items(get(json, "access"));
    let field = |name: &str| decode(get(&access[1], name));
    let premise = decode(get(json, "premise"));
    let (access, premise) = if text(&access[0]) == "pg" {
        (
            object(Instance::PostgresAccess(Arc::new(PostgresAccess {
                host: field("host"),
                port: field("port"),
                database: field("database"),
                user: field("user"),
                password: field("password"),
                sslmode: field("sslmode"),
                ca_file: field("ca_file"),
            }))),
            object(Instance::PostgresDeploymentPremise(Arc::new(
                PostgresDeploymentPremise {
                    schemas: premise,
                    verify: pietto_execution::py::Value::Str("trust".into()),
                },
            ))),
        )
    } else {
        (
            object(Instance::MySQLAccess(Arc::new(MySQLAccess {
                host: field("host"),
                port: field("port"),
                database: field("database"),
                user: field("user"),
                password: field("password"),
                ca_file: field("ca_file"),
                account: field("account"),
                roles: field("roles"),
            }))),
            object(Instance::MySQLDeploymentPremise(Arc::new(
                MySQLDeploymentPremise {
                    schemas: premise,
                    verify: pietto_execution::py::Value::Str("trust".into()),
                },
            ))),
        )
    };
    let limits = get(json, "limits");
    let limit = |name: &str| decode(get(limits, name));
    let limits = object(Instance::ExecutionLimits(Arc::new(ExecutionLimits {
        batch_rows: limit("batch_rows"),
        batch_bytes: limit("batch_bytes"),
        max_rows: limit("max_rows"),
        max_bytes: limit("max_bytes"),
        seconds: limit("seconds"),
        second_run: Value::Bool(true),
    })));
    [
        Value::Str(PyStr::from(text(get(json, "route")).as_str())),
        access,
        premise,
        limits,
        decode(get(json, "isolation")),
        decode(get(json, "values")),
        decode(get(json, "parameters")),
    ]
}

fn checked(result: &_saved::CheckedRequest) -> Json {
    let (binding, supplied, access, limits, schemas, named) = result;
    let access = match access {
        Access::PostgresAccess(a) => vec![
            s(&a.host),
            int(a.port),
            s(&a.database),
            s(&a.user),
            s(&a.password),
            s(&a.sslmode),
            opt(a.ca_file.as_deref()),
        ],
        Access::MySQLAccess(a) => vec![
            s(&a.host),
            int(a.port),
            s(&a.database),
            s(&a.user),
            s(&a.password),
            s(&a.ca_file),
            s(&a.account),
            s(&a.roles),
            Json::Bool(a.verify_identity),
            Json::Bool(a.loopback_tls_exception),
            s(&a.transaction_observation),
        ],
    };
    let list = |values: &[PyValue]| Json::Array(values.iter().map(encode_py).collect());
    Json::Array(vec![
        s("ok"),
        binding.as_ref().map_or(Json::Null, |b| list(&b.values)),
        binding.as_ref().map_or(Json::Null, |b| list(&b.parameters)),
        list(supplied),
        Json::Array(access),
        Json::Array(vec![
            int(limits.batch_rows),
            int(limits.batch_bytes),
            int(limits.max_rows),
            int(limits.max_bytes),
            Json::Float(limits.seconds),
        ]),
        Json::Array(schemas.iter().map(encode).collect()),
        named.as_ref().map_or(Json::Null, |pairs| {
            Json::Array(
                (pairs.iter())
                    .map(|(k, v)| {
                        // The dump writes a key bare: a `str` (checked by `_parameters`).
                        let key = match k {
                            Value::Str(text) => Json::Str(text.clone()),
                            other => encode(other),
                        };
                        Json::Array(vec![key, encode(v)])
                    })
                    .collect(),
            )
        }),
    ])
}

#[test]
fn checked_requests_match_the_oracle() {
    let path = std::env::var("PIETTO_CHECKED_VECTORS").unwrap_or_else(|_| {
        concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/tests/fixtures/checked.vectors"
        )
        .to_owned()
    });
    let projects = projects::Projects::read();
    let vectors = std::fs::read_to_string(&path).unwrap();
    // `supported_compatibility()`: the schema versions and a code identity of the right shape (the
    // identity is the build's own; R-W9-26).
    let supported: Vec<CompiledValue> = (VERSIONS.iter())
        .map(|v| CompiledValue::Int(*v))
        .chain([CompiledValue::Str("0".repeat(64))])
        .collect();
    let loud = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        if !WAITING.get() {
            loud(info)
        }
    }));
    let workspace = object(Instance::WorkspaceRef(Arc::new(WorkspaceRef {
        root: "root".to_owned(),
        identity: "ws-1".to_owned(),
    })));
    let operation = Value::Str(PyStr::from(format!("op-{}", "0".repeat(32)).as_str()));
    let (mut equal, mut waiting, mut differ) = (0, 0, Vec::new());
    let mut kinds = std::collections::BTreeMap::<String, usize>::new();
    for raw in vectors.lines() {
        let line = pyvalue::json_read::loads(&PyStr::from(raw), &mut Default::default()).unwrap();
        let line = words::public(line);
        let input = text(get(&line, "input"));
        let args = get(&line, "args");
        let arg = |key: &str| Value::Str(PyStr::from(text(get(args, key)).as_str()));
        let policy = match args {
            Json::Object(items)
                if items.iter().any(
                    |(k, _)| matches!(k, Key::Str(s) if s.as_str() == Some("literal_policy")),
                ) =>
            {
                arg("literal_policy")
            }
            _ => Value::Str(PyStr::from("preserve")),
        };
        let query = _query::compile_query(
            &project(projects.join(&input), args),
            &arg("module"),
            &arg("kind"),
            &arg("name"),
            &arg("dialect"),
            &arg("emission_contract"),
            &policy,
            &supported,
        )
        .unwrap_or_else(|_| panic!("{input}: compiles"));
        let query = object(Instance::CompiledQuery(query));
        let collection = match _saved::_collection_entry(&query) {
            Ok(()) => Json::Array(vec![s("ok")]),
            Err(e) => rejected(&e.failure),
        };
        let mut cases = vec![(
            "collection".to_owned(),
            get(&line, "collection").clone(),
            collection,
        )];
        for case in items(get(&line, "cases")) {
            let case = items(case);
            let [
                route,
                access,
                premise,
                limits,
                isolation,
                values,
                parameters,
            ] = request(&case[1]);
            let flag = |key: &str| matches!(get(&case[1], key), Json::Bool(true));
            WAITING.set(true);
            let got = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                match _saved::_checked_request(
                    &workspace,
                    &query,
                    &operation,
                    &route,
                    &access,
                    &premise,
                    &limits,
                    &isolation,
                    &values,
                    &Value::None,
                    flag("allow_guard_sql"),
                    &parameters,
                    flag("restating"),
                    &supported,
                ) {
                    Ok(result) => checked(&result),
                    Err(e) => rejected(&e.failure),
                }
            }));
            WAITING.set(false);
            match got {
                Ok(got) => cases.push((text(&case[0]), case[2].clone(), got)),
                Err(_) => waiting += 1,
            }
        }
        for (name, want, got) in cases {
            if want == got {
                equal += 1;
            } else {
                let kind = |v: &Json| match v {
                    Json::Array(items) => match items.first() {
                        Some(Json::Str(a)) if a.as_str() == Some("rejected") => {
                            format!("rejected:{:?}", items.get(3))
                        }
                        Some(Json::Str(a)) => a.as_str().unwrap_or_default().to_owned(),
                        _ => "?".to_owned(),
                    },
                    _ => "?".to_owned(),
                };
                *kinds
                    .entry(format!("{name}: {} -> {}", kind(&want), kind(&got)))
                    .or_default() += 1;
                differ.push(format!("{input} {name}\n  want: {want:?}\n  rust: {got:?}"));
            }
        }
    }
    let _ = std::panic::take_hook();
    for d in differ.iter().take(8) {
        eprintln!("{d}");
    }
    eprintln!(
        "checked requests: {equal} equal, {} differ, {waiting} waiting on pietto-exec: {kinds:#?}",
        differ.len()
    );
    assert!(differ.is_empty());
    // A panic (a `todo!()` or a bug) is no witness: none may remain.
    assert_eq!(waiting, 0, "cases waiting on pietto-exec");
}

/// Each `<prefix>-<32 hex digits>` identity (workspace, job, binding, generation, operation) named
/// by its first use, so two runs with their own random identities compare.
fn symbolic(text: &str, names: &mut std::collections::HashMap<String, String>) -> String {
    let chars: Vec<char> = text.chars().collect();
    let word = |c: char| c.is_alphanumeric() || c == '_';
    let (mut out, mut i) = (String::new(), 0);
    while i < chars.len() {
        if chars[i].is_ascii_lowercase() && (i == 0 || !word(chars[i - 1])) {
            let j = i + chars[i..]
                .iter()
                .take_while(|c| c.is_ascii_lowercase())
                .count();
            let end = j + 33;
            if end <= chars.len()
                && chars[j] == '-'
                && chars[j + 1..end]
                    .iter()
                    .all(|c| matches!(c, '0'..='9' | 'a'..='f'))
                && (end == chars.len() || !word(chars[end]))
            {
                let n = names.len();
                let prefix: String = chars[i..j].iter().collect();
                let token: String = chars[i..end].iter().collect();
                out.push_str(
                    names
                        .entry(token)
                        .or_insert_with(|| format!("<{prefix}#{n}>")),
                );
                i = end;
                continue;
            }
        }
        out.push(chars[i]);
        i += 1;
    }
    out
}

/// `dump_save.reply`.
fn operation_reply(r: &pietto_execution::execution::_workspace::OperationReply) -> Json {
    let result = (r.result.iter())
        .map(|(k, v)| Json::Array(vec![Json::Str(k.clone()), v.clone()]))
        .collect();
    Json::Array(vec![
        s(&r.operation),
        s(&r.kind),
        s(&r.job),
        int(r.sequence),
        Json::Array(result),
        s(&r.observation),
    ])
}

#[test]
fn save_registrations_match_the_oracle() {
    use pietto_execution::execution::_workspace;
    use std::ops::ControlFlow;
    let path = std::env::var("PIETTO_SAVE_VECTORS").unwrap_or_else(|_| {
        concat!(env!("CARGO_MANIFEST_DIR"), "/tests/fixtures/save.vectors").to_owned()
    });
    let projects = projects::Projects::read();
    let work = std::path::PathBuf::from(concat!(env!("CARGO_TARGET_TMPDIR"), "/save-work"));
    let _ = std::fs::remove_dir_all(&work);
    std::fs::create_dir_all(&work).unwrap();
    let vectors = std::fs::read_to_string(&path).unwrap();
    let supported: Vec<CompiledValue> = (VERSIONS.iter())
        .map(|v| CompiledValue::Int(*v))
        .chain([CompiledValue::Str("0".repeat(64))])
        .collect();
    let isolation = Value::Str(PyStr::from("stable"));
    // Off the qualified build the store refuses its profile: the workspace is laid past it (as
    // pietto-jobs' dumps are), each step that opens it is that refusal and the oracle's refusals
    // before it stand; the operation read after each step needs the store. 0.2.3's
    // `storage_profile` refuses a platform other than Linux before it reads the SQLite build.
    let qualified = pietto_execution::execution::_sqlite::qualified_build();
    let profile_refused = if cfg!(target_os = "linux") {
        "workspace_engine_mismatch"
    } else {
        "workspace_platform_mismatch"
    };
    let (mut equal, mut refused, mut differ) = (0, 0, Vec::new());
    let mut previous: Option<(Value, [Value; 7])> = None;
    for (n, raw) in vectors.lines().enumerate() {
        let line = pyvalue::json_read::loads(&PyStr::from(raw), &mut Default::default()).unwrap();
        let line = words::public(line);
        let input = text(get(&line, "input"));
        let args = get(&line, "args");
        let arg = |key: &str| Value::Str(PyStr::from(text(get(args, key)).as_str()));
        let policy = match args {
            Json::Object(items)
                if items.iter().any(
                    |(k, _)| matches!(k, Key::Str(s) if s.as_str() == Some("literal_policy")),
                ) =>
            {
                arg("literal_policy")
            }
            _ => Value::Str(PyStr::from("preserve")),
        };
        let query = _query::compile_query(
            &project(projects.join(&input), args),
            &arg("module"),
            &arg("kind"),
            &arg("name"),
            &arg("dialect"),
            &arg("emission_contract"),
            &policy,
            &supported,
        )
        .unwrap_or_else(|_| panic!("{input}: compiles"));
        let query = object(Instance::CompiledQuery(query));
        let base = request(get(&line, "request"));
        let root = work.join(format!("w{n}")).to_str().unwrap().to_owned();
        let created = _workspace::create_workspace(
            &Value::Str(PyStr::from(root.as_str())),
            &Value::Int(PyInt::from(1_i64 << 30)),
        )
        .or_else(|e| match e.failure.detail.as_deref() {
            Some(category) if category == profile_refused && !qualified => Ok(laid(&root)),
            _ => Err(e),
        })
        .unwrap_or_else(|_| panic!("{input}: a workspace"));
        let identity = &created.identity;
        let other = format!(
            "{}{}",
            &identity[..identity.len() - 1],
            if identity.ends_with('0') { "1" } else { "0" }
        );
        let reference = |root: &str, identity: &str| {
            object(Instance::WorkspaceRef(Arc::new(WorkspaceRef {
                root: root.to_owned(),
                identity: identity.to_owned(),
            })))
        };
        let real = reference(&created.root, identity);
        let mut jobs = std::collections::HashMap::<String, Option<String>>::new();
        let (mut want_names, mut got_names) = Default::default();
        for step in items(get(&line, "steps")) {
            let step = items(step);
            let name = text(&step[0]);
            let (query, base) = match (&previous, text(&step[1]).as_str()) {
                (Some((query, base)), "previous") => (query, base),
                _ => (&query, &base),
            };
            let [route, access, premise, limits, _, _, parameters] = base;
            let operation = text(&step[2]);
            let job = match &step[3] {
                Json::Null => Value::None,
                spec => {
                    let spec = items(spec);
                    match text(&spec[0]).as_str() {
                        "text" => match &spec[1] {
                            Json::Str(job) => Value::Str(job.clone()),
                            other => panic!("job {other:?}"),
                        },
                        _ => (jobs.get(&text(&spec[1])).cloned().flatten())
                            .map_or(Value::None, |job| Value::Str(PyStr::from(job.as_str()))),
                    }
                }
            };
            let workspace = match text(&step[4]).as_str() {
                "ref" => real.clone(),
                "identity" => reference(&created.root, &other),
                _ => reference(&format!("{}-missing", created.root), identity),
            };
            let got = match _saved::_checked_request(
                &workspace,
                query,
                &Value::Str(PyStr::from(operation.as_str())),
                route,
                access,
                premise,
                limits,
                &isolation,
                &Value::None,
                &job,
                false,
                parameters,
                false,
                &supported,
            ) {
                Err(e) => rejected(&e.failure),
                Ok((binding, supplied, _, _, _, named)) => {
                    let binding = binding.expect("a binding");
                    let (w, template, job) = _saved::_request_parts(&workspace, query, &job);
                    match _saved::_registered(
                        w,
                        template,
                        &operation,
                        route.text().unwrap(),
                        "stable",
                        job,
                        &binding,
                        &supported,
                    ) {
                        Err(e) => rejected(&e.failure),
                        Ok(ControlFlow::Break(r)) => {
                            jobs.insert(name.clone(), r.job.clone());
                            Json::Array(vec![
                                s("reply"),
                                s(&r.workspace),
                                r.operation.as_deref().map_or(Json::Null, operation_reply),
                                opt(r.job.as_deref()),
                                opt(r.generation.as_deref()),
                                opt(r.admission.as_deref()),
                                s(&r.terminal),
                                opt(r.settlement.as_deref()),
                                Json::Bool(r.cleanup.is_none()),
                            ])
                        }
                        Ok(ControlFlow::Continue((job, generation))) => {
                            jobs.insert(name.clone(), Some(job.clone()));
                            let named = named.as_ref().map_or(Json::Null, |pairs| {
                                Json::Array(
                                    (pairs.iter())
                                        .map(|(k, v)| {
                                            let Value::Str(key) = k else { panic!("key") };
                                            Json::Array(vec![Json::Str(key.clone()), encode(v)])
                                        })
                                        .collect(),
                                )
                            });
                            Json::Array(vec![
                                s("captured"),
                                s(&job),
                                s(&generation),
                                route.text().map_or(Json::Null, s),
                                s("stable"),
                                Json::Array(supplied.iter().map(encode_py).collect()),
                                named,
                            ])
                        }
                    }
                }
            };
            let after = match _workspace::operation_result(
                &real,
                &Value::Str(PyStr::from(operation.as_str())),
            ) {
                Ok(None) => Json::Null,
                Ok(Some(r)) => operation_reply(&r),
                Err(e) => rejected(&e.failure),
            };
            let dumped = |json: &Json| {
                let text = pyvalue::json::dumps(json, &Default::default()).unwrap();
                text.as_str().unwrap().to_owned()
            };
            let (want, got) = if qualified {
                let mut want = step[5].clone();
                if let Json::Array(items) = &mut want
                    && items.first() == Some(&s("captured"))
                {
                    // Whose template 0.2.3 ran, the query's or the stored job's: now the query's.
                    items.remove(3);
                }
                (vec![want, step[6].clone()], vec![got, after])
            } else {
                (vec![step[5].clone()], vec![got])
            };
            let want = symbolic(&dumped(&Json::Array(want)), &mut want_names);
            let got = symbolic(&dumped(&Json::Array(got)), &mut got_names);
            if want == got {
                equal += 1;
            } else if !qualified && got.contains(profile_refused) {
                refused += 1;
            } else {
                differ.push(format!("{input} {name}\n  want: {want}\n  rust: {got}"));
            }
        }
        let _ = std::fs::remove_dir_all(&root);
        previous = Some((query, base));
    }
    for d in differ.iter().take(8) {
        eprintln!("{d}");
    }
    eprintln!(
        "save registrations (qualified build: {qualified}): {equal} equal, {refused} refused, {} differ",
        differ.len()
    );
    assert!(differ.is_empty() && equal > 0 && (qualified || refused > 0));
}

/// A v7 workspace laid past the store's profile check, with the profile injected.
fn laid(root: &str) -> Arc<WorkspaceRef> {
    use pietto_jobs::_project::project_job_workspace as w;
    let (root, parent, name) = w::_canonical_root(root).unwrap();
    let profile = w::StorageProfile::new(
        "3.53.1".into(),
        "test".into(),
        "ext4".into(),
        "/".into(),
        "rw".into(),
    );
    let ws = w::_create_profiled(root, parent, name, 1 << 30, 5.0, w::FORMAT_V7, profile).unwrap();
    let laid = WorkspaceRef {
        root: ws.root.clone(),
        identity: ws.identity.clone(),
    };
    ws.close().unwrap();
    Arc::new(laid)
}
