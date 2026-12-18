//! Real stdio transcripts with a fixed project. No MCP SDK or database.
use pietto_review::input;
use serde_json::{Value, json};
use std::io::Write;
use std::process::{Command, Stdio};

fn command(query: &str) -> Command {
    selected("postgres", query)
}

fn selected(dialect: &str, query: &str) -> Command {
    let mut cmd = Command::new(env!("CARGO_BIN_EXE_pietto-mcp"));
    cmd.current_dir(
        std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../examples/projects")
            .join(dialect),
    )
    .args([
        "--project",
        ".",
        "--module",
        "main.pietto",
        "--dialect",
        dialect,
        "--query",
        query,
        "--contract",
        "contract.json",
    ]);
    cmd
}

fn exchange(command: &mut Command, wire: &[u8]) -> Vec<Value> {
    let mut child = command
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    child.stdin.take().unwrap().write_all(wire).unwrap();
    let out = child.wait_with_output().unwrap();
    assert!(out.status.success() && out.stderr.is_empty());
    assert!(out.stdout.ends_with(b"\n"));
    out.stdout
        .split_inclusive(|b| *b == b'\n')
        .map(|line| {
            let response = input::parse(line).unwrap();
            assert_eq!(response["jsonrpc"], "2.0");
            assert_ne!(
                response.get("result").is_some(),
                response.get("error").is_some()
            );
            response
        })
        .collect()
}

fn structured(response: &Value) -> &Value {
    let tool = &response["result"];
    assert_eq!(tool["content"][0]["type"], "text");
    let report = &tool["structuredContent"];
    assert_eq!(
        &input::parse(tool["content"][0]["text"].as_str().unwrap().as_bytes()).unwrap(),
        report
    );
    for key in ["execution", "result_reading"] {
        assert_eq!(report[key], json!({"limitation":"unknown"}));
    }
    report
}

const READY: &str = r#"{"jsonrpc":"2.0","method":"initialize","id":1,"params":{"protocolVersion":"2025-11-25","clientInfo":{"name":"test","version":"1"},"capabilities":{}}}
{"jsonrpc":"2.0","method":"notifications/initialized"}
"#;

#[test]
fn fixed_tools_keep_cli_disclosure_bound_to_the_launcher() {
    let wire = format!(
        "{READY}{}",
        r#"{"jsonrpc":"2.0","method":"ping","id":2}
{"jsonrpc":"2.0","method":"tools/list","id":3}
{"jsonrpc":"2.0","method":"tools/call","id":"4","params":{"name":"check","arguments":{},"_meta":{"progressToken":7}}}
{"jsonrpc":"2.0","method":"tools/call","id":4,"params":{"name":"compile"}}
{"jsonrpc":"2.0","method":"tools/call","id":5,"params":{"name":"capabilities"}}
"#
    );
    for details in [false, true] {
        let mut cmd = command("order_totals");
        if details {
            cmd.arg("--details");
        }
        let out = exchange(&mut cmd, wire.as_bytes());
        assert_eq!(out.len(), 6);
        assert_eq!(out[0]["result"]["capabilities"], json!({"tools":{}}));
        assert_eq!(out[0]["result"]["protocolVersion"], "2025-11-25");
        assert_eq!(out[1]["result"], json!({}));
        let tools = out[2]["result"]["tools"].as_array().unwrap();
        assert_eq!(tools.len(), 3);
        for (i, name) in ["check", "compile", "capabilities"].iter().enumerate() {
            let tool = &tools[i];
            assert_eq!(tool["name"], *name);
            assert_eq!(tool["annotations"]["readOnlyHint"], true);
            assert_eq!(
                tool["inputSchema"],
                json!({"type":"object","properties":{},"additionalProperties":false})
            );
            let response = &out[3 + i];
            assert_eq!(response["result"]["isError"], false);
            let report = structured(response);
            assert_eq!(report["status"], ["CHECKED", "VERIFIED", "VERIFIED"][i]);
            assert_eq!(report["exit"], 0);
            if details && i == 0 {
                assert_eq!(report["document"]["command"], "check");
            }
            if i == 2 {
                assert_eq!(report["check"], json!({"ok":true}));
                assert_eq!(
                    report["sql_emission"],
                    json!({"status":"VERIFIED","limitation":null})
                );
                if details {
                    assert_eq!(report["document"]["format"], "pietto.capabilities.v1");
                }
            }
            if details && i == 1 {
                assert!(
                    report["document"]["sql"]
                        .as_str()
                        .unwrap()
                        .contains("SELECT")
                );
            }
            if !details {
                assert!(report.get("document").is_none());
                for private in [
                    "main.pietto",
                    "order_totals",
                    "SELECT ",
                    "app.lines",
                    "contract.json",
                ] {
                    assert!(!response.to_string().contains(private));
                }
            }
        }
        assert_eq!(out[3]["id"], "4");
        assert_eq!(out[4]["id"], 4);
    }
}

fn modern(id: i64, method: &str, mut params: Value) -> Value {
    params["_meta"] = json!({
        "io.modelcontextprotocol/protocolVersion":"2026-07-28",
        "io.modelcontextprotocol/clientCapabilities":{}
    });
    json!({"jsonrpc":"2.0","id":id,"method":method,"params":params})
}

fn transcript(requests: &[Value]) -> String {
    requests.iter().map(|r| format!("{r}\n")).collect()
}

#[test]
fn discovery_is_optional_and_modern_results_are_independent_of_prior_calls() {
    let mut discover = modern(1, "server/discover", json!({}));
    discover["params"]["_meta"]["io.modelcontextprotocol/clientInfo"] =
        json!({"name":"private_client","version":"1"});
    let list = modern(2, "tools/list", json!({}));
    let check = modern(3, "tools/call", json!({"name":"check"}));
    let wire = transcript(&[discover, list.clone(), check.clone(), list.clone()]);
    let out = exchange(&mut command("order_totals"), wire.as_bytes());
    assert_eq!(out.len(), 4);
    let discovery = &out[0]["result"];
    assert_eq!(
        discovery["supportedVersions"],
        json!(["2026-07-28", "2025-11-25"])
    );
    assert_eq!(discovery["capabilities"], json!({"tools":{}}));
    for response in &out {
        let result = &response["result"];
        assert_eq!(result["resultType"], "complete");
        assert_eq!(
            result["_meta"]["io.modelcontextprotocol/serverInfo"],
            json!({
                "name":"pietto-mcp","version":env!("CARGO_PKG_VERSION")
            })
        );
        assert!(!response.to_string().contains("private_client"));
    }
    assert_eq!(out[1], out[3]);
    assert_eq!(structured(&out[2])["status"], "CHECKED");
    let fresh = exchange(
        &mut command("order_totals"),
        transcript(&[check, list]).as_bytes(),
    );
    assert_eq!(fresh[0], out[2]);
    assert_eq!(fresh[1], out[1]);
}

#[test]
fn modern_and_legacy_share_tools_and_disclosure_in_all_four_dialects() {
    for (dialect, query) in [
        ("postgres", "order_totals"),
        ("mysql", "balances"),
        ("duckdb", "wait_summary"),
        ("sqlite", "event_calendar"),
    ] {
        let mut wire = READY.to_string();
        for (index, name) in ["check", "compile", "capabilities"].iter().enumerate() {
            let params = json!({"name":name,"arguments":{}});
            wire.push_str(&transcript(&[
                modern(100 + index as i64, "tools/call", params.clone()),
                json!({"jsonrpc":"2.0","id":index+2,"method":"tools/call","params":params}),
            ]));
        }
        let out = exchange(&mut selected(dialect, query), wire.as_bytes());
        assert_eq!(out.len(), 7);
        for (i, pair) in out[1..].as_chunks::<2>().0.iter().enumerate() {
            assert_eq!(pair[0]["result"]["resultType"], "complete");
            assert!(pair[1]["result"].get("resultType").is_none());
            let report = structured(&pair[0]);
            assert_eq!(report, structured(&pair[1]));
            assert_eq!(
                report["status"],
                ["CHECKED", "VERIFIED", "VERIFIED"][i],
                "{dialect}: {report}"
            );
            for private in [query, "SELECT ", "main.pietto", "contract.json"] {
                assert!(!report.to_string().contains(private));
            }
        }
    }
}

#[test]
fn bad_request_metadata_cannot_downgrade_or_change_disclosure() {
    const VERSION: &str = "io.modelcontextprotocol/protocolVersion";
    const CAPS: &str = "io.modelcontextprotocol/clientCapabilities";
    let good = modern(12, "tools/call", json!({"name":"capabilities"}));
    let mut missing_caps = good.clone();
    missing_caps["params"]["_meta"]
        .as_object_mut()
        .unwrap()
        .remove(CAPS);
    let mut missing_version = good.clone();
    missing_version["params"]["_meta"]
        .as_object_mut()
        .unwrap()
        .remove(VERSION);
    let mut malformed = good.clone();
    malformed["params"]["_meta"][CAPS] = json!("private");
    let mut unsupported = good.clone();
    unsupported["params"]["_meta"][VERSION] = json!("2031-03-14");
    let mut invalid_identity = good.clone();
    invalid_identity["params"]["_meta"]["io.modelcontextprotocol/clientInfo"] =
        json!({"version":1});
    let mut opaque = good.clone();
    opaque["params"]["_meta"]["details"] = json!(true);
    let wire = format!(
        "{READY}{}",
        transcript(&[
            missing_caps,
            missing_version,
            malformed,
            invalid_identity,
            json!({"jsonrpc":"2.0","method":"server/discover","id":2}),
            unsupported,
            modern(8, "ping", json!({})),
            modern(9, "tools/call", json!({"name":"execute"})),
            modern(
                10,
                "tools/call",
                json!({"name":"capabilities","arguments":{"query":"private"}})
            ),
            opaque,
            good
        ])
    );
    let out = exchange(&mut command("order_totals"), wire.as_bytes());
    assert_eq!(out.len(), 12);
    for response in &out[1..=5] {
        assert_eq!(response["error"]["code"], -32602);
    }
    assert_eq!(
        out[6]["error"],
        json!({"code":-32022,"message":"Unsupported protocol version",
        "data":{"supported":["2026-07-28","2025-11-25"],"requested":"2031-03-14"}})
    );
    assert_eq!(out[7]["error"]["code"], -32601);
    assert_eq!(out[8]["error"]["code"], -32602);
    assert_eq!(out[9]["result"]["isError"], true);
    assert_eq!(out[9]["result"]["resultType"], "complete");
    assert_eq!(structured(&out[9])["status"], "INVALID_ARGUMENTS");
    assert_eq!(out[10], out[11]);
    assert_eq!(structured(&out[11])["status"], "VERIFIED");
    for hidden in ["private", "order_totals", "main.pietto"] {
        assert!(!json!(out).to_string().contains(hidden));
    }
}

#[test]
fn modern_selection_failures_hide_the_query_and_only_details_adds_a_document() {
    let wire = transcript(&[modern(1, "tools/call", json!({"name":"capabilities"}))]);
    let query = "absent_private_query";
    let plain = exchange(&mut command(query), wire.as_bytes());
    let full = exchange(command(query).arg("--details"), wire.as_bytes());
    let summary = structured(&plain[0]);
    assert_eq!(summary["status"], "INPUT_REJECTED");
    for private in [query, "main.pietto", "contract.json", "SELECT "] {
        assert!(!plain[0].to_string().contains(private));
    }
    let mut details = structured(&full[0]).clone();
    assert!(
        details
            .as_object_mut()
            .unwrap()
            .remove("document")
            .is_some()
    );
    assert_eq!(&details, summary);
}

#[test]
fn discovery_does_not_supply_metadata_for_later_calls() {
    let wire = transcript(&[
        modern(1, "server/discover", json!({})),
        json!({"jsonrpc":"2.0","id":2,"method":"tools/list"}),
        json!({"jsonrpc":"2.0","id":3,"method":"tools/call","params":{"name":"check","_meta":{}}}),
        modern(3, "tools/call", json!({"name":"check"})),
    ]);
    let out = exchange(&mut command("order_totals"), wire.as_bytes());
    assert_eq!(out.len(), 4);
    for response in &out[1..3] {
        assert_eq!(response["error"]["code"], -32602);
    }
    assert_eq!(structured(&out[3])["status"], "CHECKED");
}

#[test]
fn handshake_and_request_ids_are_connection_scoped() {
    let wire = r#"{"jsonrpc":"2.0","method":"tools/list","id":1}
{"jsonrpc":"2.0","method":"initialize","id":2,"params":{}}
{"jsonrpc":"2.0","method":"initialize","id":3,"params":{"protocolVersion":"old","clientInfo":{"name":"test","version":"1"},"capabilities":{}}}
{"jsonrpc":"2.0","method":"ping","id":4}
{"jsonrpc":"2.0","method":"notifications/initialized","params":{"details":true}}
{"jsonrpc":"2.0","method":"tools/call","id":5,"params":{"name":"compile"}}
{"jsonrpc":"2.0","method":"notifications/initialized","params":{}}
{"jsonrpc":"2.0","method":"tools/call","params":{"name":"compile"}}
{"jsonrpc":"2.0","method":"initialize","id":6}
{"jsonrpc":"2.0","method":"tools/list","id":4}
{"jsonrpc":"2.0","method":"ping","id":7}
"#;
    let out = exchange(&mut command("order_totals"), wire.as_bytes());
    assert_eq!(out.len(), 8);
    for (index, code) in [
        (0, -32002),
        (1, -32602),
        (4, -32002),
        (5, -32600),
        (6, -32600),
    ] {
        assert_eq!(out[index]["error"]["code"], code);
    }
    assert_eq!(out[2]["result"]["protocolVersion"], "2025-11-25");
    assert_eq!(out[3]["result"], json!({}));
    assert_eq!(out[7]["result"], json!({}));
}

#[test]
fn malformed_calls_and_tool_failures_are_distinct() {
    let wire = format!(
        "{READY}{}",
        r#"{"jsonrpc":"2.0","method":"ping","id":null}
[]
{"jsonrpc":"2.0","method":"tools/call","id":2,"params":{"name":"check","\u006eame":"compile"}}
{"jsonrpc":"2.0","method":"private","id":3}
{"jsonrpc":"2.0","method":"tools/call","id":4,"params":{"name":"private"}}
{"jsonrpc":"2.0","method":"tools/call","id":5,"params":{"name":"compile","arguments":[]}}
{"jsonrpc":"2.0","method":"tools/call","id":6,"params":{"name":"compile","details":true}}
{"jsonrpc":"2.0","method":"tools/call","id":7,"params":{"name":"compile","arguments":{"project":"../private","details":true}}}
{"jsonrpc":"2.0","method":"tools/call","id":8,"params":{"name":"compile","arguments":{}}}
"#
    );
    let out = exchange(&mut command("private"), wire.as_bytes());
    assert_eq!(out.len(), 10);
    for (index, code) in [-32600, -32600, -32700, -32601, -32602, -32602, -32602]
        .iter()
        .enumerate()
    {
        assert_eq!(out[index + 1]["error"]["code"], *code);
    }
    for (response, status) in [(&out[8], "INVALID_ARGUMENTS"), (&out[9], "INPUT_REJECTED")] {
        assert_eq!(response["result"]["isError"], true);
        assert_eq!(structured(response)["status"], status);
    }
    assert!(!json!(out).to_string().contains("private"));
}

#[test]
fn over_budget_ids_are_echoed_without_losing_the_next_request() {
    let long = "x".repeat(257);
    let request = |id: &str| json!({"jsonrpc":"2.0","method":"ping","id":id});
    let wire = format!(
        "{READY}{}\n{}\n{}\n",
        request(&long),
        json!({"method":"ping"}),
        request("ok")
    );
    let out = exchange(&mut command("order_totals"), wire.as_bytes());
    assert_eq!(out[1]["id"], long);
    assert_eq!(out[1]["error"]["code"], -32600);
    assert_eq!(out[2]["error"]["code"], -32600);
    assert_eq!(out[3]["id"], "ok");
    assert_eq!(out[3]["result"], json!({}));
}

#[test]
fn startup_rejects_override_attempts_before_reading_stdin() {
    for mut cmd in [
        command("--output"),
        command("two words"),
        {
            let mut cmd = command("order_totals");
            cmd.args(["--details", "--details"]);
            cmd
        },
        {
            let mut cmd = command("order_totals");
            cmd.args(["--project", "../private"]);
            cmd
        },
        {
            let mut cmd = command("order_totals");
            cmd.args(["--output", "private"]);
            cmd
        },
    ] {
        let result = cmd.output().unwrap();
        assert_eq!(result.status.code(), Some(2));
        assert!(result.stdout.is_empty());
        assert!(
            !String::from_utf8(result.stderr)
                .unwrap()
                .contains("private")
        );
    }
}

#[test]
fn one_stdio_session_tracks_repair_and_later_regression_without_disclosing_edits() {
    use std::fs;
    use std::io::{BufRead, BufReader};

    let mut cmd = command("order_totals");
    let root = std::env::temp_dir().join(format!("pietto-mcp-edits-{}", std::process::id()));
    fs::create_dir(&root).unwrap();
    let example = cmd.get_current_dir().unwrap();
    let report = fs::read_to_string(example.join("main.pietto")).unwrap();
    let broken = report.replace("qty *", "missing_quantity *");
    for f in ["pietto.toml", "contract.json"] {
        fs::copy(example.join(f), root.join(f)).unwrap();
    }
    let file = root.join("main.pietto");
    fs::write(&file, &broken).unwrap();
    let mut child = cmd
        .current_dir(&root)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    let mut reader = BufReader::new(child.stdout.take().unwrap());
    for (id, body, ok) in [(1, &broken, false), (2, &report, true), (3, &broken, false)] {
        fs::write(&file, body).unwrap();
        let request = modern(id, "tools/call", json!({"name":"capabilities"}));
        writeln!(child.stdin.as_mut().unwrap(), "{request}").unwrap();
        let mut line = String::new();
        reader.read_line(&mut line).unwrap();
        for withheld in [
            "missing_quantity",
            "unit_cents",
            "order_totals",
            "main.pietto",
            "SELECT ",
        ] {
            assert!(!line.contains(withheld));
        }
        let reply = input::parse(line.as_bytes()).unwrap();
        assert_eq!(reply["id"], id);
        let result = structured(&reply);
        assert_eq!(result["check"]["ok"], ok);
        assert_eq!(
            result["sql_emission"]["status"],
            if ok { "VERIFIED" } else { "BLOCKED" }
        );
        if !ok {
            let diag = &result["diagnostics"][0];
            assert_eq!(diag["severity"], "error");
            assert!(diag["location"]["line"].as_u64().unwrap() > 0);
        }
        assert_eq!(&fs::read_to_string(&file).unwrap(), body);
    }
    let output = child.wait_with_output().unwrap();
    assert!(output.status.success() && output.stderr.is_empty());
    fs::remove_dir_all(&root).unwrap();
}
