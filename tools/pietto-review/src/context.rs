//! Project review adapter. The caller owns the fixed target and permission
//! to disclose it. Only the operation can vary between requests.
use pietto_diag::details::{lookup, split};
use pietto_emit::_project::{project_sql_emission_cli::DIALECTS, project_warehouse::Dialect};
use pietto_project_core::_project::model::ProjectDiscoveryErrorKind;
use serde_json::{Value, json};

mod lineage;

const MAX_DOCUMENT: usize = 1024 * 1024;
const MAX_ITEMS: usize = 64;
const MAX_RELATED: usize = 8;

fn path(value: &str, root: bool) -> bool {
    if root && value == "." {
        return true;
    }
    if value.len() > 4096 || value.contains(['\\', ':']) || value.chars().any(char::is_control) {
        return false;
    }
    let relative = if root {
        value
            .strip_prefix('/')
            .or_else(|| value.strip_prefix("./"))
            .unwrap_or(value)
    } else {
        value
    };
    relative.split('/').all(|part| {
        !matches!(part, "" | "." | "..") && part.trim() == part && !part.starts_with('-')
    })
}

pub fn valid_target(
    project: &str,
    module: &str,
    query: &str,
    dialect: &str,
    contract: &str,
) -> bool {
    path(project, true)
        && path(module, false)
        && path(contract, false)
        && DIALECTS.contains(&dialect)
        && (1..=4096).contains(&query.len())
        && !query.as_bytes()[0].is_ascii_digit()
        && query
            .bytes()
            .all(|b| b == b'_' || b.is_ascii_alphanumeric())
}

pub fn report(
    operation: &str,
    project: &str,
    module: &str,
    query: &str,
    dialect: &str,
    contract: &str,
    detailed: bool,
) -> Value {
    if !valid_target(project, module, query, dialect, contract) {
        return json!({"status":"INVALID_REQUEST"});
    }
    let captured = match operation {
        "check" => crate::run(&["check", "--project", project, "--format", "json"]),
        "lineage" if detailed => crate::run(&[
            "explain",
            "--lineage",
            "--project",
            project,
            "--module",
            module,
            "--format",
            "json",
        ]),
        "compile" | "capabilities" => crate::run(&[
            if operation == "compile" {
                "emit-sql"
            } else {
                "capabilities"
            },
            "--project",
            project,
            "--module",
            module,
            "--kind",
            "query",
            "--name",
            query,
            "--dialect",
            dialect,
            "--emission-contract",
            contract,
            "--format",
            "json",
        ]),
        _ => return json!({"status":"INVALID_REQUEST"}),
    };
    let selection = Some(Selection {
        dialect,
        query: Some((module, query)),
    });
    summarize(operation, captured, detailed, selection)
        .unwrap_or_else(|| json!({"status":"UNKNOWN"}))
}

/// Supply the request directly. Reading process stdin here would consume the next
/// protocol frame. Keep the validated CLI document separate from the public summary.
pub fn compile_request(
    project: &str,
    dialect: &str,
    contract: &str,
    request: Vec<u8>,
) -> Option<(Value, Value)> {
    use pietto_emit::_project::project_sql_emission_cli::run_project_emit_sql_reading;
    let arguments = [
        "--project",
        project,
        "--request",
        "-",
        "--dialect",
        dialect,
        "--emission-contract",
        contract,
        "--format",
        "json",
    ]
    .map(pyvalue::PyStr::from);
    let mut input = Some(request);
    let result = pietto_cli_core::cli::on_command_stack(|| {
        run_project_emit_sql_reading(
            &arguments,
            80,
            pietto_argparse::Version::ANCHOR,
            None,
            None,
            &mut || input.take(),
        )
    })
    .ok()?;
    if result.written || !result.stderr.is_empty() || result.stdout.len() > MAX_DOCUMENT {
        return None;
    }
    let mut report = summarize(
        "compile",
        (result.exit_code, result.stdout.clone(), vec![]),
        true,
        Some(Selection {
            dialect,
            query: None,
        }),
    )?;
    let document = report.as_object_mut()?.remove("document")?;
    Some((report, document))
}

// Restrict codes to the reviewed check / emission families of docs/spec/diagnostics.md.
// An unfamiliar code never becomes a new free-text channel.
fn code(value: &Value) -> Option<&str> {
    let text = value.as_str()?;
    let bytes = text.as_bytes();
    if bytes.len() != 9 || !text.starts_with("PIE-") || !bytes[5..].iter().all(u8::is_ascii_digit) {
        return None;
    }
    let number = text.get(5..)?.parse::<u16>().ok()?;
    let known = match bytes[4] {
        b'B' => (1000..=1008).contains(&number),
        b'I' => number == 1000,
        b'P' => matches!(number, 1000 | 1003..=1009 | 1011..=1012),
        // PIE-S2114 and PIE-S2116 are single-file diagnostics.
        b'S' => matches!(number,
            2001..=2006 | 2102..=2107 | 2110..=2113 | 2115 | 2117 | 2202 |
            2301..=2399 | 2401..=2403 | 2501..=2504 | 2601..=2604 |
            2701..=2708 | 2801..=2808 | 2901..=2909),
        _ => false,
    };
    known.then_some(text)
}

fn location(value: &Value) -> Value {
    let mut result = json!({});
    // The caller wrote the text of a request, and its client never sees it: a place there tells
    // only how long a hidden path is.
    if value["path"] == "-" {
        return result;
    }
    for name in ["line", "column", "end_line", "end_column"] {
        if let Some(n) = value[name]
            .as_u64()
            .filter(|v| (1..=u32::MAX as u64).contains(v))
        {
            result[name] = json!(n);
        }
    }
    result
}

// Forward only fixed compiler vocabulary: a registered compile-time word, or
// an `internal_*` label, which only the compiler writes. A plausible spelling
// is not evidence that an arbitrary CLI string is safe to disclose.
fn blocker_detail(row: &Value) -> Option<&str> {
    let detail = row
        .get("detail")
        .unwrap_or(&row["subject"]["detail"])
        .as_str()?;
    (matches!(split(detail), Ok((None, _)))
        || lookup(detail).is_some_and(|word| !word.compile.is_empty()))
    .then_some(detail)
}

fn cli_error_kind(row: &Value) -> Option<&str> {
    let kind = row["kind"].as_str()?;
    (ProjectDiscoveryErrorKind::ALL
        .iter()
        .any(|k| k.value() == kind)
        || matches!(
            kind,
            "usage"
                | "unsupported_dialect"
                | "emission_contract_read"
                | "emission_contract_schema"
                | "emission_selector"
                | "request_input"
        ))
    .then_some(kind)
}

fn items(rows: &[Value], truncated: &mut bool) -> Vec<Value> {
    *truncated |= rows.len() > MAX_ITEMS;
    rows.iter()
        .take(MAX_ITEMS)
        .map(|item| {
            let mut out =
                json!({"code":code(&item["code"]),"location":location(&item["location"])});
            if out["code"]
                .as_str()
                .is_some_and(|value| value.starts_with("PIE-B"))
                && let Some(detail) = blocker_detail(item)
            {
                out["detail"] = json!(detail);
            }
            if let Some(s @ ("error" | "warning" | "info")) = item["severity"].as_str() {
                out["severity"] = json!(s);
            }
            // Diagnostics wrap a location. Blockers carry it directly.
            if let Some(related) = item["related_locations"]
                .as_array()
                .or_else(|| item["related"].as_array())
                .filter(|a| !a.is_empty())
            {
                *truncated |= related.len() > MAX_RELATED;
                out["related_locations"] = Value::Array(
                    related
                        .iter()
                        .take(MAX_RELATED)
                        .map(|r| location(r.get("location").unwrap_or(r)))
                        .collect(),
                );
            }
            out
        })
        .collect()
}

struct Selection<'a> {
    dialect: &'a str,
    query: Option<(&'a str, &'a str)>,
}

impl Selection<'_> {
    fn matches_emission(&self, doc: &Value) -> bool {
        if doc["target"]["family"] != self.dialect {
            return false;
        }
        let owner = &doc["request"]["owner"];
        if let Some((module, name)) = self.query
            && (owner["module"] != module || owner["name"] != name || owner["kind"] != "query")
        {
            return false;
        }
        if Dialect::named(self.dialect).is_some() {
            doc["format"] == "pietto.warehouse-sql.v1"
                && doc["target"]["release"] == "offline"
                && doc["requirements"] == json!([{"kind":"offline_only"}])
        } else {
            matches!(
                doc["format"].as_str(),
                Some("pietto.sql-emission.v1" | "pietto.sql-emission.v2")
            )
        }
    }
}

fn summarize(
    operation: &str,
    (exit, stdout, stderr): (i64, Vec<u8>, Vec<u8>),
    detailed: bool,
    selection: Option<Selection<'_>>,
) -> Option<Value> {
    // Capture still uses the CLI's own project and presentation budgets.
    if !stderr.is_empty() || stdout.len() > MAX_DOCUMENT {
        return None;
    }
    let doc = crate::input::parse(&stdout).ok()?;
    let diagnostics = doc["diagnostics"].as_array()?;
    if exit == 0 && diagnostics.iter().any(|d| d["severity"] == "error") {
        return None;
    }
    let (status, blockers, errors): (&str, &[Value], &[Value]) = match operation {
        "check" | "lineage"
            if doc["mode"] == "project"
                && match operation {
                    "check" => doc["schema_version"] == 2 && doc["command"] == "check",
                    _ => detailed && doc["format"] == "pietto.lineage.v1",
                } =>
        {
            let errors = doc["cli_errors"].as_array()?;
            let status = match (exit, doc["ok"].as_bool()?, errors.len()) {
                (0, true, 0) => "CHECKED",
                (1, false, 0) => "BLOCKED",
                (2, false, 1..) => "INPUT_REJECTED",
                _ => return None,
            };
            (status, &[], errors)
        }
        "compile" => match (exit, doc["format"].as_str()?, doc["status"].as_str()?) {
            (0, _, "VERIFIED")
                if selection.as_ref()?.matches_emission(&doc)
                    && doc["sql"]
                        .as_str()
                        .is_some_and(|sql| !sql.trim().is_empty())
                    && doc.get("blockers").is_none()
                    && doc.get("cli_errors").is_none() =>
            {
                ("VERIFIED", &[], &[])
            }
            (1, "pietto.sql-emission.v1", "BLOCKED")
            | (2, "pietto.sql-emission.v1", "INPUT_REJECTED")
                if doc.get("sql").is_none() =>
            {
                (
                    doc["status"].as_str()?,
                    doc["blockers"].as_array()?,
                    doc["cli_errors"].as_array()?,
                )
            }
            _ => return None,
        },
        "capabilities" if doc["format"] == "pietto.capabilities.v1" => {
            let selection = selection.as_ref()?;
            let (module, query) = selection.query?;
            let dialect = selection.dialect;
            let runtime = if Dialect::named(dialect).is_some() {
                "unsupported"
            } else {
                "unknown"
            };
            let request = &doc["selection"];
            if request["kind"] != "query"
                || request["module"] != module
                || request["name"] != query
                || request["dialect"] != dialect
                || doc["execution"]["limitation"] != runtime
                || doc["result_reading"]["limitation"] != runtime
            {
                return None;
            }
            let checked = doc["check"].get("ok")?;
            let emission = &doc["sql_emission"];
            let status = emission["status"].as_str()?;
            let limitation = emission.get("limitation")?;
            let blockers = emission["blockers"].as_array()?;
            let errors = doc["cli_errors"].as_array()?;
            // Pass through the compiler's limitation verdict. A blocker code
            // alone cannot distinguish missing evidence from non-support.
            match (exit, status, checked, limitation.as_str()) {
                (0, "VERIFIED", Value::Bool(true), None)
                    if limitation.is_null() && blockers.is_empty() && errors.is_empty() => {}
                (1, "BLOCKED", Value::Bool(_), Some("unknown" | "unsupported"))
                    if errors.is_empty() => {}
                (2, "INPUT_REJECTED", Value::Bool(_) | Value::Null, Some("unknown"))
                    if !errors.is_empty() => {}
                _ => return None,
            }
            (status, blockers, errors)
        }
        _ => return None,
    };
    let mut truncated = errors.len() > MAX_ITEMS;
    let brief = items(diagnostics, &mut truncated);
    let blocked = items(blockers, &mut truncated);
    let mut out = json!({
        "status": status, "exit": exit,
        "diagnostic_count": diagnostics.len(), "diagnostics": brief,
        "blocker_count": blockers.len(), "blockers": blocked,
        "cli_error_count": errors.len(), "truncated": truncated,
    });
    if !errors.is_empty() {
        out["cli_errors"] = errors
            .iter()
            .take(MAX_ITEMS)
            .map(|row| json!({"kind":cli_error_kind(row)}))
            .collect();
    }
    if operation == "capabilities" {
        out["check"] = json!({"ok":doc["check"]["ok"]});
        out["sql_emission"] =
            json!({"status":status,"limitation":doc["sql_emission"]["limitation"]});
    }
    // The lineage CLI document covers the entire module. Even with details
    // the client may trace only the query the launcher selected.
    if operation == "lineage" {
        if status == "CHECKED" {
            let (module, query) = selection?.query?;
            out["lineage"] = lineage::project(&doc, module, query)?;
        } else if !doc.get("relations")?.is_null() {
            return None;
        }
    } else if detailed {
        out["document"] = doc;
    }
    Some(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{fs, path::PathBuf};
    const EXAMPLE: &str = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../examples/projects/postgres"
    );
    fn invoke(op: &str, root: &str, detail: bool) -> Value {
        report(
            op,
            root,
            "main.pietto",
            "order_totals",
            "postgres",
            "contract.json",
            detail,
        )
    }

    #[test]
    fn detailed_documents_match_cli() {
        let root = fs::canonicalize(EXAMPLE).unwrap();
        let root = root.to_str().unwrap();
        for (op, status, args) in [
            (
                "check",
                "CHECKED",
                vec!["check", "--format", "json", "--project", root],
            ),
            (
                "compile",
                "VERIFIED",
                vec![
                    "emit-sql",
                    "--format",
                    "json",
                    "--project",
                    root,
                    "--dialect",
                    "postgres",
                    "--emission-contract",
                    "contract.json",
                    "--kind",
                    "query",
                    "--name",
                    "order_totals",
                    "--module",
                    "main.pietto",
                ],
            ),
        ] {
            let (exit, bytes, err) = crate::run(&args);
            assert_eq!(exit, 0);
            assert!(err.is_empty());
            let mut detail = invoke(op, root, true);
            assert_eq!(detail["status"], status);
            assert_eq!(
                detail.as_object_mut().unwrap().remove("document").unwrap(),
                serde_json::from_slice::<Value>(&bytes).unwrap()
            );
            assert_eq!(detail, invoke(op, root, false));
            assert_eq!(detail["diagnostic_count"], 0);
            assert!(!detail.to_string().contains("order_"));
        }
        let missing = report(
            "compile",
            root,
            "main.pietto",
            "private_query",
            "postgres",
            "contract.json",
            false,
        );
        assert_eq!(missing["status"], "INPUT_REJECTED");
        assert_eq!(missing["cli_error_count"], 1);
        assert!(!missing.to_string().contains("private"));
    }

    #[test]
    fn warnings_and_errors_keep_coordinates_without_names() {
        struct Temp(PathBuf);
        impl Drop for Temp {
            fn drop(&mut self) {
                let _ = fs::remove_dir_all(&self.0);
            }
        }
        let dir = std::env::temp_dir().join(format!("pietto-context-{}", std::process::id()));
        fs::create_dir(&dir).unwrap();
        let tmp = Temp(dir);
        let root = tmp.0.to_str().unwrap();
        for name in ["pietto.toml", "contract.json"] {
            fs::copy(PathBuf::from(EXAMPLE).join(name), tmp.0.join(name)).unwrap();
        }
        let source = r#"shape Line:
    order_id: Int
    qty: Int
    unit_cents: Int
source lines: Line = postgres.table("app.lines")
query order_totals:
    from lines
    let private_alias = lines
    left join private_alias on lines.order_id == private_alias.order_id
    where private_alias.qty > 4321
    select lines.order_id
"#;
        let file = tmp.0.join("main.pietto");
        fs::write(&file, source).unwrap();
        for (op, status) in [("check", "CHECKED"), ("compile", "VERIFIED")] {
            let detailed = invoke(op, root, true);
            assert_eq!(detailed["status"], status, "{detailed}");
            let brief = invoke(op, root, false);
            assert_eq!(brief["diagnostic_count"], 1);
            let warning = &brief["diagnostics"][0];
            assert_eq!(warning["code"], "PIE-S2383");
            assert_eq!(warning["severity"], "warning");
            for key in ["line", "column", "end_line", "end_column"] {
                assert_eq!(
                    warning["location"][key],
                    detailed["document"]["diagnostics"][0]["location"][key]
                );
            }
            assert!(warning["location"]["line"].is_number());
            for hidden in [
                "private_alias",
                "lines",
                "4321",
                "main.pietto",
                "order_totals",
                root,
            ] {
                assert!(!brief.to_string().contains(hidden));
            }
        }
        fs::write(
            file,
            source.replace("private_alias.qty", "private_alias.unknown_field"),
        )
        .unwrap();
        for op in ["check", "compile"] {
            let brief = invoke(op, root, false);
            assert_eq!(brief["status"], "BLOCKED", "{brief}");
            assert_eq!(brief["exit"], 1);
            assert_eq!(brief["diagnostics"][0]["severity"], "error");
            assert!(!brief.to_string().contains("unknown_field"));
        }
    }

    fn check_doc(diags: Value) -> Value {
        json!({"schema_version":2,"command":"check","mode":"project","ok":true,
            "diagnostics":diags,"cli_errors":[]})
    }
    #[test]
    fn project_codes_preserve_their_slots_among_withheld_diagnostics() {
        let codes = [2114, 2115, 2116, 2117, 2390, 2393, 2394, 2403, 2808, 2809];
        let rows = codes.map(|id| json!({"code":format!("PIE-S{id}"),"message":"private"}));
        let mut truncated = false;
        let summary = items(&rows, &mut truncated);
        assert!(!truncated);
        for (i, id) in codes.iter().enumerate() {
            let expected = if matches!(id, 2114 | 2116 | 2809) {
                Value::Null
            } else {
                rows[i]["code"].clone()
            };
            assert_eq!(summary[i], json!({"code":expected,"location":{}}));
        }
    }
    #[test]
    fn unfamiliar_fields_do_not_escape_and_lists_are_bounded() {
        let d = json!({"code":"PIE-S9999","severity":"private","message":"private",
            "location":{"path":"private","line":2,"column":"private","end_line":-1},
            "related_locations":vec![json!({"location":{"line":5,"column":4,"path":"private"}});MAX_RELATED+1]});
        let doc = check_doc(json!(vec![d; MAX_ITEMS + 1]));
        let out = summarize(
            "check",
            (0, serde_json::to_vec(&doc).unwrap(), vec![]),
            false,
            None,
        )
        .unwrap();
        assert_eq!(out["truncated"], true);
        assert_eq!(out["diagnostic_count"], MAX_ITEMS + 1);
        assert_eq!(out["diagnostics"].as_array().unwrap().len(), MAX_ITEMS);
        assert_eq!(out["diagnostics"][0]["location"], json!({"line":2}));
        let related = out["diagnostics"][0]["related_locations"]
            .as_array()
            .unwrap();
        assert_eq!(related.len(), MAX_RELATED);
        assert_eq!(related[0], json!({"line":5,"column":4}));
        for text in ["private", "PIE-S9999"] {
            assert!(!out.to_string().contains(text));
        }
    }
    #[test]
    fn blockers_keep_only_coordinates_and_known_codes() {
        let doc = json!({
            "format":"pietto.sql-emission.v1","status":"BLOCKED","diagnostics":[],"cli_errors":[],
            "blockers":[{
                "code":"PIE-B1003","location":{"line":3,"column":5,"path":"private"},
                "related":[{"path":"private","line":12,"column":7}],
                "subject":{"detail":"private"},"suggestion":"private"
            }]
        });
        let brief = summarize(
            "compile",
            (1, serde_json::to_vec(&doc).unwrap(), vec![]),
            false,
            None,
        )
        .unwrap();
        assert_eq!(
            brief["blockers"],
            json!([{
                "code":"PIE-B1003","location":{"line":3,"column":5},
                "related_locations":[{"line":12,"column":7}]
            }])
        );
        assert_eq!(brief["blocker_count"], 1);
        assert!(!brief.to_string().contains("private"));
    }

    #[test]
    fn a_blocker_forwards_a_registered_detail_and_no_other_word() {
        for (detail, forwarded) in [
            ("text_literal_nul_not_admitted", true), // DuckDB only
            ("window_sum_frame_not_admitted", true), // SQLite only
            ("internal_artifact_correspondence", true),
            ("private_table_not_admitted", false),
            ("private", false),
        ] {
            let row = json!({"subject":{"detail":detail}});
            assert_eq!(blocker_detail(&row), forwarded.then_some(detail));
        }
    }

    #[test]
    fn capabilities_require_the_fixed_selection_and_only_disclose_known_values() {
        let mut doc = json!({
            "format":"pietto.capabilities.v1",
            "selection":{"kind":"query","module":"private.pietto","name":"private_query","dialect":"mysql"},
            "check":{"ok":true,"message":"private"},
            "sql_emission":{"status":"BLOCKED","limitation":"unknown","blockers":[{
                "code":"PIE-B1003","detail":"private_identifier","location":{"path":"private.pietto","column":2}
            }],"message":"private"},
            "execution":{"limitation":"unknown"},"result_reading":{"limitation":"unknown"},
            "diagnostics":[],"cli_errors":[]
        });
        let summary = |exit, doc: &Value| {
            summarize(
                "capabilities",
                (exit, serde_json::to_vec(doc).unwrap(), vec![]),
                false,
                Some(Selection {
                    dialect: "mysql",
                    query: Some(("private.pietto", "private_query")),
                }),
            )
        };
        let brief = summary(1, &doc).unwrap();
        assert_eq!(
            brief["blockers"],
            json!([{"code":"PIE-B1003","location":{"column":2}}])
        );
        assert!(!brief.to_string().contains("private"));
        assert!(summary(0, &doc).is_none());
        doc["sql_emission"]["limitation"] = json!("private");
        assert!(summary(1, &doc).is_none());
        doc["sql_emission"] =
            json!({"status":"INPUT_REJECTED","limitation":"unknown","blockers":[]});
        doc["cli_errors"] =
            json!([{"kind":"private"},{"kind":"emission_selector","message":"private"}]);
        let brief = summary(2, &doc).unwrap();
        assert_eq!(
            brief["cli_errors"],
            json!([{"kind":null},{"kind":"emission_selector"}])
        );
        assert!(!brief.to_string().contains("private"));
        doc["selection"]["dialect"] = json!("postgres");
        assert!(summary(2, &doc).is_none());
    }

    #[test]
    fn unknown_or_oversized_results_never_become_successes() {
        let ok = serde_json::to_vec(&check_doc(json!([]))).unwrap();
        for capture in [
            (1, ok.clone(), vec![]),
            (
                0,
                serde_json::to_vec(&check_doc(json!([{"severity":"error"}]))).unwrap(),
                vec![],
            ),
            (0, ok, b"private".to_vec()),
            (0, b"private".to_vec(), vec![]),
            (0, vec![b' '; MAX_DOCUMENT + 1], vec![]),
            (0, br#"{"status":"new","diagnostics":[]}"#.to_vec(), vec![]),
        ] {
            assert!(summarize("check", capture, true, None).is_none());
        }
        for doc in [
            json!({"format":"pietto.sql-emission.v1","status":"VERIFIED","diagnostics":[]}),
            json!({"format":"pietto.sql-emission.v1","status":"VERIFIED","diagnostics":[],"sql":"x","blockers":[{}]}),
            json!({"format":"pietto.sql-emission.v3","status":"VERIFIED","diagnostics":[],"sql":"x"}),
        ] {
            assert!(
                summarize(
                    "compile",
                    (0, serde_json::to_vec(&doc).unwrap(), vec![]),
                    false,
                    None,
                )
                .is_none()
            );
        }
    }
    #[test]
    fn arguments_cannot_select_options_or_other_paths() {
        let fixed = [
            "check",
            ".",
            "main.pietto",
            "q",
            "postgres",
            "contract.json",
        ];
        for index in 0..fixed.len() {
            for value in [
                "--output",
                "--output=secret",
                "-o",
                "--",
                "../secret",
                "a/../b",
                "a//b",
                "a/--output",
                "\\tmp",
                "a\0b",
                "a\nb",
                "",
            ] {
                let mut args = fixed;
                args[index] = value;
                let [op, project, module, query, dialect, contract] = args;
                assert_eq!(
                    report(op, project, module, query, dialect, contract, true),
                    json!({"status":"INVALID_REQUEST"})
                );
            }
        }
        for input in ["/absolute", "C:/data", "./other", "/", "a/.", "a/.."] {
            assert!(!path(input, false));
        }
        assert!(path("a b/project", true));
        assert!(path("models/main.pietto", false));
    }
}
