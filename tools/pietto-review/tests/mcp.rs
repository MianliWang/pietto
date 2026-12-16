//! Real stdio transcripts with a fixed project. No MCP SDK or database.
use pietto_review::input;
use serde_json::{Value, json};
use std::io::Write;
use std::process::{Command, Stdio};

fn command(query: &str) -> Command {
    let mut cmd = Command::new(env!("CARGO_BIN_EXE_pietto-mcp"));
    cmd.current_dir(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../examples/projects/postgres"
    ))
    .args([
        "--project",
        ".",
        "--module",
        "main.pietto",
        "--dialect",
        "postgres",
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
"#
    );
    for details in [false, true] {
        let mut cmd = command("order_totals");
        if details {
            cmd.arg("--details");
        }
        let out = exchange(&mut cmd, wire.as_bytes());
        assert_eq!(out.len(), 5);
        assert_eq!(out[0]["result"]["capabilities"], json!({"tools":{}}));
        assert_eq!(out[0]["result"]["protocolVersion"], "2025-11-25");
        assert_eq!(out[1]["result"], json!({}));
        let tools = out[2]["result"]["tools"].as_array().unwrap();
        assert_eq!(tools.len(), 2);
        for (i, name) in ["check", "compile"].iter().enumerate() {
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
            assert_eq!(report["status"], ["CHECKED", "VERIFIED"][i]);
            assert_eq!(report["exit"], 0);
            if details && i == 0 {
                assert_eq!(report["document"]["command"], "check");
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
