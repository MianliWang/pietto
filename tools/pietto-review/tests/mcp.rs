//! Real stdio transcripts with a fixed project. No MCP SDK or database.
use pietto_review::{context, input};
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
        assert_eq!(tools.len(), if details { 4 } else { 3 });
        if details {
            let lineage = &tools[3];
            assert_eq!(lineage["name"], "lineage");
            assert_eq!(lineage["inputSchema"]["properties"]["output"]["minimum"], 0);
            let fields = &lineage["outputSchema"]["properties"];
            assert!(fields.get("lineage").is_some() && fields.get("document").is_none());
        }
        for (i, name) in ["check", "compile", "capabilities"].iter().enumerate() {
            let tool = &tools[i];
            assert_eq!(tool["name"], *name);
            assert_eq!(tool["annotations"]["readOnlyHint"], true);
            assert_eq!(tool["annotations"]["openWorldHint"], false);
            let properties = &tool["outputSchema"]["properties"];
            assert_eq!(properties.get("document").is_some(), details);
            assert_eq!(properties.get("sql_emission").is_some(), i == 2);
            assert_eq!(
                tool["inputSchema"],
                json!({"type":"object","properties":{},"additionalProperties":false})
            );
            let response = &out[3 + i];
            assert_eq!(response["result"]["isError"], false);
            let report = structured(response);
            assert!(
                report
                    .as_object()
                    .unwrap()
                    .keys()
                    .all(|key| properties.get(key).is_some())
            );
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
fn tracing_fields_requires_a_detailed_query_and_uses_only_output_positions() {
    let call = |args| modern(1, "tools/call", json!({"name":"lineage","arguments":args}));
    let wire = transcript(&[
        call(json!({"output":2})),
        call(json!({"output":"private"})),
        call(json!({"output":-1})),
        call(json!({"output":3})),
        call(json!({"output":0,"query":"private"})),
        call(json!({"uses":"entries.seq"})),
    ]);
    for mut cmd in [command("order_totals"), orders(), {
        let mut cmd = orders();
        cmd.arg("--details");
        cmd
    }] {
        let replies = exchange(&mut cmd, wire.as_bytes());
        assert!(replies.iter().all(|r| r["error"]["code"] == -32602));
    }
    let replies = exchange(
        selected("mysql", "balances").arg("--details"),
        wire.as_bytes(),
    );
    let report = structured(&replies[0]);
    assert_eq!(report["status"], "CHECKED");
    let trace = &report["lineage"];
    let outputs = trace["outputs"].as_array().unwrap();
    assert_eq!(outputs.len(), 1);
    assert_eq!(outputs[0]["position"], 2);
    assert_eq!(outputs[0]["values"][0]["leaf"]["field"], "delta_cents");
    assert_eq!(outputs[0]["rows"][0]["role"], "window_order");
    assert_eq!(outputs[0]["rows"][0]["leaf"]["field"], "seq");
    assert_eq!(trace["rows"][0]["role"], "order");
    for (i, reply) in replies[1..].iter().enumerate() {
        let report = structured(reply);
        assert_eq!(report["status"], "INVALID_ARGUMENTS");
        assert_eq!(
            report["argument"],
            if i < 3 { "output" } else { "arguments" }
        );
        assert!(!report.to_string().contains("private"));
        assert!(report.get("lineage").is_none());
    }
}

#[test]
fn logical_lineage_follows_upstream_fields_without_forwarding_the_module() {
    use std::fs;
    let mut cmd = command("report");
    let root = std::env::temp_dir().join(format!("pietto-mcp-lineage-{}", std::process::id()));
    fs::create_dir(&root).unwrap();
    // Deliberately omit the contract. Authored lineage has no dialect.
    let example = cmd.get_current_dir().unwrap();
    fs::copy(example.join("pietto.toml"), root.join("pietto.toml")).unwrap();
    let mut source = fs::read_to_string(example.join("main.pietto")).unwrap();
    source.push_str(
        r#"
query hidden_orders:
    from lines
    where qty > 0
    select:
        order_id
        gross = qty * unit_cents
        private_flag = "never_return_me"

query report:
    from hidden_orders
    group by order_id
    select:
        order_id
        total = sum(gross)
        n = count()
        flag = "hide_this_literal"
"#,
    );
    let file = root.join("main.pietto");
    fs::write(&file, &source).unwrap();
    cmd.current_dir(&root).arg("--details");
    let wire = format!(
        "{READY}{}\n",
        json!({"jsonrpc":"2.0","id":2,"method":"tools/call","params":{"name":"lineage"}})
    );
    let replies = exchange(&mut cmd, wire.as_bytes());
    let report = structured(&replies[1]);
    assert_eq!(report["status"], "CHECKED", "{report}");
    let trace = &report["lineage"];
    let outputs = &trace["outputs"];
    let field = |name| json!({"source":"lines","field":name,"module":"main.pietto","package":null});
    assert_eq!(
        trace["rows"],
        json!([
            {"role":"filter","leaf":field("qty")},{"role":"group","leaf":field("order_id")}
        ])
    );
    assert_eq!(outputs[1]["name"], "total");
    assert_eq!(
        outputs[1]["values"],
        json!([
            {"leaf":field("qty"),"function":"sum","transform":"aggregate"},
            {"leaf":field("unit_cents"),"function":"sum","transform":"aggregate"}
        ])
    );
    assert_eq!(
        outputs[2]["values"],
        json!([{"leaf":null,"function":"count","transform":"aggregate"}])
    );
    assert_eq!(
        outputs[3]["values"],
        json!([{"leaf":null,"function":null,"transform":"literal"}])
    );
    assert_eq!(trace["direct_unknown_reads"], json!([]));
    for hidden in [
        "order_totals",
        "hidden_orders",
        "gross",
        "private_flag",
        "never_return_me",
        "hide_this_literal",
        "app.lines",
        "document",
        "physical",
        "hops",
    ] {
        assert!(!report.to_string().contains(hidden));
    }
    let absent = exchange(
        command("absent").current_dir(&root).arg("--details"),
        wire.as_bytes(),
    );
    assert_eq!(structured(&absent[1])["status"], "UNKNOWN");
    assert!(!absent[1].to_string().contains("qty"));
    fs::write(file, source.replace("sum(gross)", "sum(private_missing)")).unwrap();
    let invalid = exchange(&mut cmd, wire.as_bytes());
    let error = structured(&invalid[1]);
    assert_eq!(error["status"], "BLOCKED");
    assert!(error["diagnostic_count"].as_u64().unwrap() > 0);
    assert!(error.get("lineage").is_none() && error.get("document").is_none());
    assert!(!error.to_string().contains("private_missing"));
    fs::remove_dir_all(root).unwrap();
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
        json!(["2026-07-28", "2025-11-25", "2025-06-18"])
    );
    assert_eq!(discovery["capabilities"], json!({"tools":{}}));
    for response in &out[..2] {
        assert_eq!(response["result"]["cacheScope"], "private");
        assert_eq!(response["result"]["ttlMs"], 0);
    }
    assert!(out[2]["result"].get("cacheScope").is_none());
    assert!(out[2]["result"].get("ttlMs").is_none());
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
        "data":{"supported":["2026-07-28","2025-11-25","2025-06-18"],"requested":"2031-03-14"}})
    );
    assert_eq!(out[7]["error"]["code"], -32601);
    assert_eq!(out[8]["error"]["code"], -32602);
    assert_eq!(out[9]["result"]["isError"], true);
    assert_eq!(out[9]["result"]["resultType"], "complete");
    assert_eq!(structured(&out[9])["status"], "INVALID_ARGUMENTS");
    assert_eq!(structured(&out[9])["argument"], "arguments");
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

fn model(dialect: &str) -> Command {
    let mut cmd = Command::new(env!("CARGO_BIN_EXE_pietto-mcp"));
    cmd.current_dir(std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../examples/models"))
        .args([
            "--project",
            ".",
            "--module",
            "models.pietto",
            "--dialect",
            dialect,
            "--contract",
            "contract.json",
            "--model",
            "orders",
        ]);
    cmd
}

fn orders() -> Command {
    let mut cmd = model("postgres");
    cmd.args([
        "--dimension",
        "mode=lines.l_shipmode",
        "--measure",
        "order_total",
        "--measure",
        "qty=lines.line_quantity",
        "--measure",
        "order_share",
    ]);
    cmd
}

fn compile_model(id: i64, arguments: Value) -> Value {
    modern(
        id,
        "tools/call",
        json!({"name":"compile_request","arguments":arguments}),
    )
}

fn shipping_contributions() -> Value {
    json!([
        {"output":"qty","scope":"group","additive":true,"overlap_keys":[]},
        {"output":"order_total","scope":"group","additive":false,"overlap_keys":["mode"]},
        {"output":"order_share","scope":"group","additive":false,"overlap_keys":["mode"]},
        {"output":"order_share","scope":"global_total","additive":true,"overlap_keys":[]}
    ])
}

fn compare_model_page(cmd: &mut Command, root: &std::path::Path, dialect: &str) {
    // A separate request written in Pietto uses the original field path for
    // the row filter and the output names for both group predicates.
    let request = json!({
        "format":"pietto.request.v1","module":"models.pietto","model":"orders",
        "dimensions":["country = customer.nation.n_name"],
        "measures":["total = order_total","order_share","n = order_count"],
        "where":[r#"orders.o_orderpriority == "Very \"high\" \\ 新""#],
        "having":["n > 0",r#"n < 3 or (n == 3 and (country > "Åland" or country is None))"#],
        "order_by":["n desc nulls first","country asc nulls last"],"limit":5
    });
    let (_, expected) = context::compile_request(
        root.to_str().unwrap(),
        dialect,
        "contract.json",
        serde_json::to_vec(&request).unwrap(),
    )
    .unwrap();
    assert_eq!(expected["status"], "VERIFIED", "{expected}");
    let args = json!({
        "dimensions":["country"], "measures":["total","order_share","n"],
        "where":[{"field":"priority","op":"eq","value":"Very \"high\" \\ 新"}],
        "having":[{"field":"n","op":"gt","value":0}],
        "order_by":[{"field":"n","direction":"desc","nulls":"first"},{"field":"country"}],
        "limit":5, "after":{"country":"Åland","n":3}
    });
    cmd.args([
        "--dimension",
        "priority=o_orderpriority",
        "--measure",
        "n=order_count",
        "--measure",
        "order_share",
        "--details",
    ]);
    let describe = modern(
        2,
        "tools/call",
        json!({"name":"describe","arguments":{
            "dimensions":["country"],"measures":["total","order_share","n"]
        }}),
    );
    let out = exchange(
        cmd,
        transcript(&[compile_model(1, args), describe]).as_bytes(),
    );
    let actual = structured(&out[0]);
    assert_eq!(actual["status"], "VERIFIED", "{dialect}: {actual}");
    assert_eq!(actual["sql"], expected["sql"], "{dialect}");
    assert_eq!(
        actual["measures"]["rollups"],
        expected["measures"]["rollups"]
    );
    assert_eq!(actual["measures"]["rollups"][1]["reason"], "ratio");
    assert_eq!(actual["measures"]["rollups"][1]["rollup"], "recompute");
    // With a country per order both contributions are additive. Their
    // overlap keys cannot tell a group from the total over all orders.
    assert_eq!(
        actual["measures"]["outputs"],
        json!([
            {"output":"total","scope":"group","additive":true,"overlap_keys":[]},
            {"output":"order_share","scope":"group","additive":true,"overlap_keys":[]},
            {"output":"order_share","scope":"global_total","additive":true,"overlap_keys":[]},
            {"output":"n","scope":"group","additive":true,"overlap_keys":[]}
        ])
    );
    let columns = expected["columns"].as_array().unwrap().iter()
        .map(|c| json!({"label":c["label"],"logical_type":c["logical_type"],"nullable":c["nullable"]}))
        .collect::<Vec<_>>();
    let catalog = structured(&out[1]);
    assert_eq!(catalog["columns"], Value::Array(columns), "{dialect}");
    assert!(!out[1].to_string().contains("priority"));
    assert!(catalog.get("sql").is_none());
}

#[test]
fn model_calls_keep_the_selection_order_and_each_contributing_branch() {
    let wire = transcript(&[
        modern(1, "tools/list", json!({})),
        modern(2, "tools/call", json!({"name":"describe"})),
        modern(
            3,
            "tools/call",
            json!({"name":"compile_request","arguments":{
            "dimensions":["mode"],"measures":["qty","order_total","order_share"]}}),
        ),
        modern(
            4,
            "tools/call",
            json!({"name":"compile_request","arguments":{"measures":["order_total"]}}),
        ),
        modern(5, "tools/call", json!({"name":"compile"})),
    ]);
    let out = exchange(&mut orders(), wire.as_bytes());
    let tools = out[0]["result"]["tools"].as_array().unwrap();
    assert_eq!(
        tools.iter().map(|t| &t["name"]).collect::<Vec<_>>(),
        ["describe", "compile_request"]
    );
    assert_eq!(
        tools[1]["inputSchema"]["properties"]["dimensions"]["items"]["enum"],
        json!(["mode"])
    );
    assert_eq!(tools[1]["inputSchema"]["additionalProperties"], false);
    let fields = &tools[1]["inputSchema"]["properties"];
    assert_eq!(
        fields["where"]["items"]["oneOf"][0]["properties"]["field"]["enum"],
        json!(["mode"])
    );
    assert_eq!(
        fields["having"]["items"]["oneOf"][1]["properties"]["field"]["enum"],
        json!(["order_total", "qty", "order_share"])
    );
    assert_eq!(
        fields["after"]["propertyNames"]["enum"],
        json!(["mode", "order_total", "qty", "order_share"])
    );
    let catalog = structured(&out[1]);
    assert_eq!(catalog["status"], "CHECKED");
    assert_eq!(catalog["model"], "orders");
    assert_eq!(catalog["dimensions"], json!(["mode"]));
    assert_eq!(
        catalog["measures"],
        json!(["order_total", "qty", "order_share"])
    );
    let amount = json!({"kind":"builtin","name":"Decimal","parameters":{"precision":34,"scale":2}});
    assert_eq!(
        catalog["columns"],
        json!([
            {"label":"mode","logical_type":{"kind":"builtin","name":"Text","parameters":null},"nullable":true},
            {"label":"order_total","logical_type":amount,"nullable":false},
            {"label":"qty","logical_type":amount,"nullable":false},
            {"label":"order_share","logical_type":{"kind":"builtin","name":"Decimal","parameters":{"precision":38,"scale":12}},"nullable":true}
        ])
    );
    let grouped = structured(&out[2]);
    assert_eq!(grouped["status"], "VERIFIED");
    assert_eq!(grouped["measures"]["outputs"], shipping_contributions());
    assert_eq!(
        grouped["measures"]["rollups"],
        json!([
            {"output":"qty","rollup":"sum","reason":"disjoint","components":[
                {"contribution":0,"role":"value","aggregate":"sum","scope":"group","overlap_keys":[]}
            ]},
            {"output":"order_total","rollup":"recompute","reason":"overlap","components":[
                {"contribution":1,"role":"value","aggregate":"sum","scope":"group","overlap_keys":["mode"]}
            ]},
            {"output":"order_share","rollup":"recompute","reason":"ratio","components":[
                {"contribution":2,"role":"numerator","aggregate":"sum","scope":"group","overlap_keys":["mode"]},
                {"contribution":3,"role":"denominator","aggregate":"sum","scope":"global_total","overlap_keys":[]}
            ]}
        ])
    );
    assert_eq!(
        structured(&out[3])["measures"]["outputs"],
        json!([
            {"output":"order_total","scope":"group","additive":true,"overlap_keys":[]}
        ])
    );
    assert_eq!(out[4]["error"]["code"], -32602);
    for hidden in [
        "models.pietto",
        "contract.json",
        "SELECT ",
        "l_shipmode",
        "lines.",
        "line_quantity",
        "o_orderkey",
        "urgent_total",
        "document",
    ] {
        assert!(!json!(&out).to_string().contains(hidden), "{hidden}");
    }
    let full = exchange(orders().arg("--details"), wire.as_bytes());
    assert_eq!(out[1], full[1]);
    for i in [2, 3] {
        let mut report = structured(&full[i]).clone();
        let sql = report.as_object_mut().unwrap().remove("sql").unwrap();
        assert!(sql.as_str().unwrap().contains("SELECT"));
        assert_eq!(structured(&out[i]), &report);
    }
}

#[test]
fn model_grants_bind_paths_roles_and_dialect_across_protocols() {
    let input = format!(
        "{READY}{}",
        r#"{"jsonrpc":"2.0","method":"tools/call","id":2,"params":{"name":"compile_request","arguments":{"dimensions":["country"],"measures":["total"]}}}
{"jsonrpc":"2.0","method":"tools/call","id":3,"params":{"name":"compile_request","arguments":{"measures":["total"]}}}
"#
    );
    let root = std::env::temp_dir().join(format!("pietto-mcp-models-{}", std::process::id()));
    std::fs::create_dir(&root).unwrap();
    for dialect in ["postgres", "mysql", "sqlite", "duckdb"] {
        let mut cmd = model(dialect);
        let source = cmd.get_current_dir().unwrap();
        for file in [
            "pietto.toml",
            "types.pietto",
            "models.pietto",
            "main.pietto",
        ] {
            std::fs::copy(source.join(file), root.join(file)).unwrap();
        }
        let binding = if dialect == "postgres" {
            source.to_owned()
        } else {
            source.join(dialect)
        };
        for file in ["contract.json", "binding.pietto"] {
            std::fs::copy(binding.join(file), root.join(file)).unwrap();
        }
        cmd.current_dir(&root).args([
            "--dimension",
            "country=customer.nation.n_name",
            "--measure",
            "total=order_total",
        ]);
        let out = exchange(&mut cmd, input.as_bytes());
        assert_eq!(out.len(), 3);
        assert_eq!(structured(&out[1])["dimensions"], json!(["country"]));
        for res in &out[1..] {
            assert_eq!(
                structured(res)["measures"]["outputs"],
                json!([{"output":"total","scope":"group","additive":true,"overlap_keys":[]}]),
                "{dialect}: {res}"
            );
        }
        compare_model_page(&mut cmd, &root, dialect);
    }
    // A total can appear before any group output. A read across the orders
    // and line branches has no single branch number in the compiler plan.
    let models = root.join("models.pietto");
    let source = std::fs::read_to_string(&models).unwrap();
    std::fs::write(
        &models,
        source.replace(
            "model orders:\n",
            "model orders:\n    all_orders = total(count())\n    per_order = lines.revenue / order_count\n",
        ),
    )
    .unwrap();
    let out = exchange(
        model("duckdb").current_dir(&root).args([
            "--dimension",
            "mode=lines.l_shipmode",
            "--dimension",
            "number=lines.l_linenumber",
            "--dimension",
            "country=customer.nation.n_name",
            "--measure",
            "grand=all_orders",
            "--measure",
            "n=order_count",
            "--measure",
            "unit=per_order",
        ]),
        transcript(&[
            compile_model(
                1,
                json!({"dimensions":["mode","number"],"measures":["grand","n"]}),
            ),
            compile_model(
                2,
                json!({"dimensions":["country"],"measures":["unit","grand"]}),
            ),
            compile_model(
                3,
                json!({"dimensions":["mode","number"],"measures":["unit"]}),
            ),
        ])
        .as_bytes(),
    );
    assert_eq!(
        structured(&out[0])["measures"]["outputs"],
        json!([
            {"output":"grand","scope":"global_total","additive":true,"overlap_keys":[]},
            {"output":"n","scope":"group","additive":false,"overlap_keys":["mode","number"]}
        ])
    );
    assert_eq!(
        structured(&out[1])["measures"]["outputs"],
        json!([
            {"output":"unit","scope":"group","additive":true,"overlap_keys":[]},
            {"output":"grand","scope":"global_total","additive":true,"overlap_keys":[]}
        ])
    );
    assert_eq!(
        structured(&out[1])["measures"]["rollups"][1]["reason"],
        "global_total"
    );
    assert_eq!(
        structured(&out[2])["measures"]["rollups"],
        json!([{"output":"unit","rollup":"recompute","reason":"ratio","components":[
            {"contribution":0,"role":"numerator","aggregate":"sum","scope":"group","overlap_keys":[]},
            {"contribution":0,"role":"denominator","aggregate":"count","scope":"group","overlap_keys":["mode","number"]}
        ]}])
    );
    for hidden in [
        "per_order",
        "all_orders",
        "revenue",
        "order_count",
        "SELECT ",
    ] {
        assert!(!json!(&out).to_string().contains(hidden));
    }
    // Model requests check the entire project. A separate query can block
    // every grant without disclosing its file, name or source in the result.
    let other = root.join("private.pietto");
    std::fs::write(
        &other,
        r#"from "binding.pietto" import source orders
query private_page:
    from orders
    select o_orderkey, o_totalprice
    order by o_totalprice
    limit 10
"#,
    )
    .unwrap();
    let blocked = exchange(
        model("duckdb")
            .current_dir(&root)
            .args(["--measure", "total=order_total", "--details"]),
        transcript(&[
            modern(1, "tools/call", json!({"name":"describe"})),
            modern(
                2,
                "tools/call",
                json!({"name":"compile_request","arguments":{"measures":["total"]}}),
            ),
        ])
        .as_bytes(),
    );
    assert_eq!(blocked.len(), 2);
    for response in &blocked {
        let report = structured(response);
        assert_eq!(report["status"], "BLOCKED");
        assert_eq!(report["diagnostics"][0]["code"], "PIE-S2389");
        assert_eq!(report["diagnostics"][0]["location"]["line"], 5);
        for hidden in ["private", "o_totalprice", "SELECT ", "document"] {
            assert!(!response.to_string().contains(hidden));
        }
    }
    std::fs::remove_file(other).unwrap();
    std::fs::write(root.join("contract.json"), b"not_a_contract").unwrap();
    let broken = exchange(
        model("duckdb")
            .current_dir(&root)
            .args(["--measure", "total=order_total", "--details"]),
        input.as_bytes(),
    );
    // A grant error is independent of the broken contract. The valid
    // selection reaches the compiler and still discloses no details.
    assert_eq!(structured(&broken[1])["status"], "INVALID_ARGUMENTS");
    assert_eq!(structured(&broken[2])["status"], "INPUT_REJECTED");
    for hidden in [
        "not_a_contract",
        "contract.json",
        "order_total",
        "SELECT ",
        "document",
    ] {
        assert!(!json!(broken).to_string().contains(hidden));
    }
    std::fs::remove_dir_all(root).unwrap();
}

#[test]
fn model_filters_use_authorized_paths_and_keep_request_metadata() {
    let args = json!({
        "dimensions":["mode"], "measures":["qty","order_total","order_share"],
        "where":[{"field":"country","op":"is_not_null"}],
        "having":[{"field":"qty","op":"ge","value":{"decimal":"2.50"}}],
        "order_by":[{"field":"mode","direction":"desc"}], "limit":2, "after":{"mode":"AIR"}
    });
    let wire = format!(
        "{READY}{}\n",
        json!({"jsonrpc":"2.0","method":"tools/call","id":2,
        "params":{"name":"compile_request","arguments":args}})
    );
    let out = exchange(
        orders().args(["--dimension", "country=customer.nation.n_name"]),
        wire.as_bytes(),
    );
    let page = structured(&out[1]);
    assert_eq!(page["status"], "VERIFIED", "{page}");
    assert_eq!(page["measures"]["outputs"], shipping_contributions());
    for word in [
        "country",
        "customer",
        "AIR",
        "2.50",
        "SELECT ",
        "document",
        "l_shipmode",
    ] {
        assert!(!out[1].to_string().contains(word), "{word}");
    }

    // The first label below introduces a let called order_month. WHERE on
    // the second label must still read the model's date, never the name.
    let mut cmd = model("postgres");
    let project = cmd.get_current_dir().unwrap().to_owned();
    cmd.args([
        "--dimension",
        "order_month=customer.nation.n_name",
        "--dimension",
        "month=order_month",
        "--measure",
        "order_count",
        "--details",
    ]);
    let args = json!({"dimensions":["order_month"],"measures":["order_count"],
        "where":[{"field":"month","op":"ge","value":"2023-01-01"}]});
    let out = exchange(&mut cmd, transcript(&[compile_model(1, args)]).as_bytes());
    let request = json!({"format":"pietto.request.v1","module":"models.pietto","model":"orders",
        "dimensions":["order_month = customer.nation.n_name"],"measures":["order_count"],
        "where":[r#"orders.order_month >= "2023-01-01""#]});
    let (_, doc) = context::compile_request(
        project.canonicalize().unwrap().to_str().unwrap(),
        "postgres",
        "contract.json",
        serde_json::to_vec(&request).unwrap(),
    )
    .unwrap();
    assert_eq!(doc["status"], "VERIFIED");
    assert_eq!(structured(&out[0])["sql"], doc["sql"]);
}

#[test]
fn pages_require_a_group_order_and_preserve_compiler_refusals() {
    let wire = transcript(&[
        compile_model(
            1,
            json!({"dimensions":["mode"],"measures":["order_total"],
            "order_by":[{"field":"order_total"}],"limit":5}),
        ),
        compile_model(
            2,
            json!({"measures":["order_total"],
            "where":[{"field":"mode","op":"eq","value":"AIR"}]}),
        ),
        compile_model(
            3,
            json!({"dimensions":["id"],"measures":["order_total"],
            "order_by":[{"field":"id"}],"after":{"id":null},"limit":1}),
        ),
        compile_model(
            4,
            json!({"dimensions":["mode"],"measures":["order_total"],
            "order_by":[{"field":"mode","nulls":"first"}],"after":{"mode":null},"limit":1}),
        ),
        compile_model(
            5,
            json!({"dimensions":["mode"],"measures":["order_total"],
            "order_by":[{"field":"mode"}],"after":{"mode":null},"limit":1}),
        ),
    ]);
    let out = exchange(
        orders().args(["--dimension", "id=o_orderkey", "--details"]),
        wire.as_bytes(),
    );
    for (i, code) in ["PIE-S2389", "PIE-S2906"].iter().enumerate() {
        let report = structured(&out[i]);
        assert_eq!(report["status"], "BLOCKED", "{report}");
        assert_eq!(report["diagnostics"][0]["code"], *code);
        assert!(!out[i].to_string().contains("AIR"));
    }
    assert_eq!(structured(&out[2])["status"], "INVALID_ARGUMENTS");
    for response in &out[..3] {
        assert!(structured(response).get("sql").is_none());
    }
    for response in &out[3..] {
        assert_eq!(structured(response)["status"], "VERIFIED");
    }
    assert_ne!(structured(&out[3])["sql"], structured(&out[4])["sql"]);
}

#[test]
fn structured_clauses_reject_unknown_fields_options_values_and_incomplete_cursors() {
    let invalid = [
        json!({"where":[{"field":"private","op":"eq","value":1}]}),
        json!({"where":[{"field":"lines.l_shipmode","op":"eq","value":"AIR"}]}),
        json!({"where":[{"field":"qty","op":"eq","value":1}]}),
        json!({"where":[{"field":"mode","op":"eq","value":null}]}),
        json!({"where":[{"field":"mode","op":"eq","value":"private\nlimit 1"}]}),
        json!({"where":[{"field":"mode","op":"eq","value":"x","expr":"private"}]}),
        json!({"where":[{"field":"mode","op":"is_null","value":"private"}]}),
        json!({"where":[{"field":"mode","op":"private","value":1}]}),
        json!({"where":vec![json!({"field":"mode","op":"is_null"});33]}),
        json!({"having":[{"field":"order_share","op":"gt","value":1}]}),
        json!({"having":[{"field":"mode","op":"eq","value":"AIR"}]}),
        json!({"having":[{"field":"qty","op":"eq","value":1.2}]}),
        json!({"having":[{"field":"qty","op":"eq","value":{"decimal":"2) or private"}}]}),
        json!({"having":[{"field":"qty","op":"ne","value":{"decimal":"2","type":"private"}}]}),
        json!({"dimensions":[],"having":[{"field":"qty","op":"gt","value":0}]}),
        json!({"order_by":[{"field":"mode","direction":"desc private"}]}),
        json!({"order_by":[{"field":"mode","nulls":"private"}]}),
        json!({"order_by":[{"field":"mode","raw":"private"}]}),
        json!({"order_by":[{"field":"mode"},{"field":"mode","direction":"desc"}]}),
        json!({"order_by":[{"field":"order_total"}]}),
        json!({"limit":-1}),
        json!({"limit":0.5}),
        json!({"limit":"1"}),
        json!({"limit":u64::MAX}),
        json!({"offset":1}),
        json!({"after":{"mode":"AIR"}}),
        json!({"after":{},"limit":2}),
        json!({"after":{"mode":[]},"limit":2}),
        json!({"after":{"mode":"AIR"},"limit":0}),
        json!({"after":{"private":null},"limit":2}),
        json!({"after":{"mode":"AIR","qty":2},"limit":2}),
        json!({"order_by":[{"field":"qty"}],"after":{"qty":2},"limit":1}),
        json!({"order_by":[{"field":"mode"},{"field":"qty"}],"after":{"mode":"AIR"},"limit":1}),
    ];
    let calls = invalid
        .into_iter()
        .enumerate()
        .map(|(i, patch)| {
            let mut args =
                json!({"dimensions":["mode"],"measures":["qty"],"order_by":[{"field":"mode"}]});
            args.as_object_mut()
                .unwrap()
                .extend(patch.as_object().unwrap().clone());
            compile_model(i as i64, args)
        })
        .collect::<Vec<_>>();
    for batch in calls.chunks(8) {
        let out = exchange(orders().arg("--details"), transcript(batch).as_bytes());
        assert_eq!(out.len(), batch.len());
        for (response, call) in out.iter().zip(batch) {
            assert_eq!(
                structured(response)["status"],
                "INVALID_ARGUMENTS",
                "{call}"
            );
            for word in ["private", "lines.", "AIR", "SELECT ", "document"] {
                assert!(!response.to_string().contains(word));
            }
        }
    }
}

#[test]
fn only_granted_labels_can_select_fields_and_client_data_cannot_change_scope() {
    let args = [
        json!({}),
        json!({"measures":[]}),
        json!({"measures":null}),
        json!({"measures":["mode"]}),
        json!({"measures":["order_total","order_total"]}),
        json!({"measures":["order_total"],"dimensions":["qty"]}),
        json!({"measures":["order_total"],"dimensions":["lines.l_shipmode"]}),
        json!({"measures":["order_total"],"dimensions":["mode","mode"]}),
        json!({"measures":["urgent_total"]}),
        json!({"measures":["lines.line_quantity"]}),
        json!({"measures":["order_total\nlimit 1"]}),
        json!({"measures":["other = order_total"]}),
        json!({"measures":["order_total"],"where":["private"]}),
        json!({"measures":["order_total"],"model":"private"}),
        json!({"measures":["order_total"],"details":true}),
        json!({"measures":["order_total"],"_meta":{}}),
        json!({"measures":["order_total"],"module":"private.pietto"}),
        json!({"measures":["order_total"],"order_by":["private"]}),
    ];
    let mut requests: Vec<_> = args
        .iter()
        .enumerate()
        .map(|(i, arg)| {
            modern(
                i as i64,
                "tools/call",
                json!({"name":"compile_request","arguments":arg}),
            )
        })
        .collect();
    requests.push(modern(
        99,
        "tools/call",
        json!({"name":"describe","arguments":{"model":"private"}}),
    ));
    let out = exchange(&mut orders(), transcript(&requests).as_bytes());
    assert_eq!(out.len(), requests.len());
    for response in out {
        assert_eq!(response["result"]["isError"], true);
        assert_eq!(structured(&response)["status"], "INVALID_ARGUMENTS");
        assert!(!response.to_string().contains("private"));
    }
    for args in [
        &[][..],
        &["--dimension", "mode"],
        &["--measure", "sum(amount)"],
        &["--measure", "bad..name"],
        &[
            "--measure",
            "name=first.second.third.fourth.fifth.six.seven.eight.nine",
        ],
        &["--measure", "qty", "--dimension", "x", "--dimension", "x"],
        &["--measure", "qty", "--dimension", "other=qty"],
        &["--measure", "title=orders.*"],
        &[
            "--measure",
            "private=private",
            "--dimension",
            "private=other",
        ],
        &["--measure", "a=one", "--measure", "b=one"],
        &["--measure", "None"],
        &["--measure", "True=order_total"],
        &["--measure", "window=order_total"],
        &["--measure", "order_total", "--dimension", "mode=lines.and"],
        &["--query", "m03", "--measure", "order_total"],
        &["--measure", "order_total", "--model", "lineitem"],
    ] {
        let refused = model("postgres").args(args).output().unwrap();
        assert_eq!(refused.status.code(), Some(2), "{args:?}");
        assert!(refused.stdout.is_empty());
        assert!(!String::from_utf8_lossy(&refused.stderr).contains("private"));
    }
    let query = exchange(
        &mut command("order_totals"),
        transcript(&requests[..1]).as_bytes(),
    );
    assert_eq!(query[0]["error"]["code"], -32602);
}

#[test]
fn model_failures_and_unknown_attributes_disclose_no_sql_or_names() {
    let wire = transcript(&[
        modern(1, "tools/call", json!({"name":"describe"})),
        modern(
            2,
            "tools/call",
            json!({"name":"compile_request","arguments":{"measures":["approved"]}}),
        ),
    ]);
    let out = exchange(
        model("postgres").args(["--measure", "approved=private_missing", "--details"]),
        wire.as_bytes(),
    );
    for r in out {
        assert_eq!(r["result"]["isError"], true);
        assert_eq!(structured(&r)["status"], "BLOCKED");
        for hidden in ["private_missing", "models.pietto", "SELECT ", "document"] {
            assert!(!r.to_string().contains(hidden));
        }
    }
}

#[test]
fn model_errors_keep_their_codes_and_a_soft_keyword_remains_a_label() {
    let requests = ["mode", "key", "is"].map(|label| {
        modern(
            1,
            "tools/call",
            json!({"name":"compile_request","arguments":{"measures":[label]}}),
        )
    });
    let out = exchange(
        model("postgres").args([
            "--measure",
            "mode=lines.l_shipmode",
            "--measure",
            "key=o_orderkey",
            "--measure",
            "is=order_total",
        ]),
        transcript(&requests).as_bytes(),
    );
    assert_eq!(structured(&out[0])["status"], "BLOCKED");
    assert_eq!(structured(&out[0])["diagnostics"][0]["code"], "PIE-S2906");
    assert_eq!(structured(&out[1])["status"], "INPUT_REJECTED");
    assert_eq!(
        structured(&out[1])["cli_errors"],
        json!([{"kind":"request_input"}])
    );
    assert_eq!(structured(&out[2])["status"], "VERIFIED");
    for hidden in ["l_shipmode", "o_orderkey", "order_total"] {
        assert!(!json!(&out).to_string().contains(hidden));
    }
}

#[test]
fn a_label_can_be_the_name_of_another_granted_member() {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../examples/models");
    for (grants, dimensions, measures, items, column) in [
        (
            [
                ["--dimension", "order_total=customer.nation.n_name"],
                ["--measure", "amount=order_total"],
                ["--measure", "n=order_count"],
            ],
            json!(["order_total"]),
            json!(["n", "amount"]),
            [
                json!(["order_total = customer.nation.n_name"]),
                json!(["n = orders.order_count", "amount = orders.order_total"]),
            ],
            "o_totalprice",
        ),
        (
            [
                ["--dimension", "order_month=customer.nation.n_name"],
                ["--dimension", "month=order_month"],
                ["--measure", "n=order_count"],
            ],
            json!(["month", "order_month"]),
            json!(["n"]),
            [
                json!([
                    "month = orders.order_month",
                    "order_month = customer.nation.n_name"
                ]),
                json!(["n = orders.order_count"]),
            ],
            "o_orderdate",
        ),
    ] {
        let request = json!({
            "format":"pietto.request.v1","module":"models.pietto","model":"orders",
            "dimensions":items[0],"measures":items[1]
        });
        let (_, expected) = context::compile_request(
            root.to_str().unwrap(),
            "postgres",
            "contract.json",
            serde_json::to_vec(&request).unwrap(),
        )
        .unwrap();
        assert!(expected["sql"].as_str().unwrap().contains(column));
        let selection = json!({"dimensions":dimensions,"measures":measures});
        let describe = modern(1, "tools/call", json!({"name":"describe"}));
        let out = exchange(
            model("postgres").args(grants.concat()).arg("--details"),
            transcript(&[describe, compile_model(2, selection)]).as_bytes(),
        );
        assert_eq!(structured(&out[0])["status"], "CHECKED", "{}", out[0]);
        assert_eq!(structured(&out[1])["sql"], expected["sql"], "{}", out[1]);
    }
}

#[test]
fn a_refused_request_shows_no_place_in_its_hidden_text() {
    let condition = json!([{"field":"country","op":"eq","value":5}]);
    let out = exchange(
        model("postgres").args([
            "--dimension",
            "country=customer.nation.n_name",
            "--measure",
            "n=order_count",
        ]),
        transcript(&[compile_model(
            1,
            json!({"measures":["n"],"where":condition}),
        )])
        .as_bytes(),
    );
    let report = structured(&out[0]);
    assert_eq!(report["status"], "BLOCKED");
    let found = report["diagnostics"].as_array().unwrap();
    assert_eq!(found[0]["code"], "PIE-S2105");
    assert!(found.iter().all(|d| d["location"] == json!({})), "{report}");
}

#[test]
fn a_result_past_the_capture_limit_is_unknown_and_fewer_fields_are_checked() {
    let mut cmd = model("postgres");
    for path in [
        "lines.l_shipmode",
        "customer.nation.n_name",
        "customer.c_mktsegment",
        "o_orderpriority",
        "order_month",
        "o_orderkey",
        "o_totalprice",
        "o_orderdate",
    ] {
        cmd.args(["--dimension", path]);
    }
    for path in [
        "lines.line_quantity",
        "lines.revenue",
        "order_total",
        "order_share",
        "avg_order",
        "order_count",
        "urgent_total",
    ] {
        cmd.args(["--measure", path]);
    }
    let describe = |arguments| {
        modern(
            1,
            "tools/call",
            json!({"name":"describe","arguments":arguments}),
        )
    };
    let calls = [
        describe(json!({})),
        describe(json!({"dimensions":["n_name"],"measures":["order_total"]})),
    ];
    let out = exchange(&mut cmd, transcript(&calls).as_bytes());
    let report = structured(&out[0]);
    assert_eq!(report["status"], "UNKNOWN");
    assert!(report["hint"].as_str().unwrap().contains("fewer fields"));
    assert_eq!(structured(&out[1])["status"], "CHECKED");
}

#[test]
fn describe_checks_a_subset_even_if_the_full_combination_is_blocked() {
    let inputs = [
        json!({}),
        json!({"measures":["total"]}),
        json!({"dimensions":[],"measures":["total","quantity"]}),
        json!({"measures":[]}),
        json!({"dimensions":["total"]}),
        json!({"measures":["quantity","quantity"]}),
        json!({"measures":["order_total"]}),
        json!({"limit":1}),
        json!({"where":[]}),
        json!({"after":{}}),
    ];
    let mut calls = vec![modern(1, "tools/list", json!({}))];
    for args in inputs {
        calls.push(modern(
            2,
            "tools/call",
            json!({"name":"describe","arguments":args}),
        ));
    }
    let out = exchange(
        model("postgres").args([
            "--dimension",
            "mode=lines.l_shipmode",
            "--measure",
            "quantity=lines.line_quantity",
            "--measure",
            "total=order_total",
            "--measure",
            "unavailable=private_missing",
            "--details",
        ]),
        transcript(&calls).as_bytes(),
    );
    let tool = &out[0]["result"]["tools"][0];
    assert_eq!(tool["name"], "describe");
    let fields = &tool["inputSchema"]["properties"];
    assert_eq!(
        fields["measures"]["items"]["enum"],
        json!(["quantity", "total", "unavailable"])
    );
    assert!(fields.get("where").is_none());
    assert_eq!(structured(&out[1])["status"], "BLOCKED");
    assert!(structured(&out[1]).get("columns").is_none());
    assert_eq!(structured(&out[2])["status"], "CHECKED");
    assert_eq!(structured(&out[2])["dimensions"], json!(["mode"]));
    assert_eq!(structured(&out[2])["measures"], json!(["total"]));
    assert_eq!(structured(&out[3])["status"], "CHECKED");
    assert_eq!(structured(&out[3])["dimensions"], json!([]));
    assert_eq!(
        structured(&out[3])["measures"],
        json!(["total", "quantity"])
    );
    for (response, names) in [
        (&out[2], ["mode", "total"]),
        (&out[3], ["total", "quantity"]),
    ] {
        let columns = structured(response)["columns"].as_array().unwrap();
        assert_eq!(
            columns.iter().map(|c| &c["label"]).collect::<Vec<_>>(),
            names
        );
    }
    for response in &out[4..] {
        assert_eq!(structured(response)["status"], "INVALID_ARGUMENTS");
    }
    for hidden in [
        "private_missing",
        "order_total",
        "lines.",
        "SELECT ",
        "models.pietto",
    ] {
        assert!(!json!(&out).to_string().contains(hidden));
    }
}

#[test]
fn model_grants_bound_the_catalog_and_a_measure_only_grant_has_no_dimensions() {
    let wire = transcript(&[
        modern(1, "tools/list", json!({})),
        modern(
            2,
            "tools/call",
            json!({"name":"compile_request","arguments":{
            "dimensions":["mode"],"measures":["total"]}}),
        ),
        modern(
            3,
            "tools/call",
            json!({"name":"compile_request","arguments":{
            "dimensions":[],"measures":["total"]}}),
        ),
    ]);
    let mut cmd = model("postgres");
    cmd.args(["--measure", "total=order_total"]);
    let out = exchange(&mut cmd, wire.as_bytes());
    assert!(
        out[0]["result"]["tools"][1]["inputSchema"]["properties"]
            .get("after")
            .is_none()
    );
    assert_eq!(
        out[0]["result"]["tools"][1]["inputSchema"]["properties"]["dimensions"]["maxItems"],
        0
    );
    assert_eq!(structured(&out[1])["status"], "INVALID_ARGUMENTS");
    assert_eq!(structured(&out[2])["status"], "VERIFIED");
    assert_eq!(
        structured(&out[2])["measures"]["outputs"][0]["output"],
        "total"
    );
    for i in 1..64 {
        cmd.arg("--dimension").arg(format!("d{i}"));
    }
    let catalog = exchange(
        &mut cmd,
        transcript(&[modern(1, "tools/list", json!({}))]).as_bytes(),
    );
    assert_eq!(
        catalog[0]["result"]["tools"][1]["inputSchema"]["properties"]["dimensions"]["maxItems"],
        63
    );
    let rejected = cmd.args(["--dimension", "d64"]).output().unwrap();
    assert_eq!(rejected.status.code(), Some(2));
    assert!(rejected.stdout.is_empty());
}

#[test]
fn a_handshake_negotiates_its_own_version_and_preserves_the_modern_catalog() {
    let list = modern(1, "tools/list", json!({}));
    for (requested, negotiated) in [
        ("2025-06-18", "2025-06-18"),
        ("2025-11-25", "2025-11-25"),
        ("2026-07-28", "2025-11-25"),
    ] {
        let wire = format!(
            "{}{}{}",
            transcript(&[modern(1, "server/discover", json!({})), list.clone()]),
            READY.replace("2025-11-25", requested),
            transcript(&[
                json!({"jsonrpc":"2.0","id":2,"method":"tools/list","params":{"_meta":{}}}),
                json!({"jsonrpc":"2.0","id":3,"method":"tools/list","params":{"cursor":"private_cursor"}}),
                json!({"jsonrpc":"2.0","id":4,"method":"tools/call","params":{"name":"describe"}}),
                list.clone(),
            ])
        );
        let out = exchange(&mut orders(), wire.as_bytes());
        assert_eq!(out.len(), 7);
        assert_eq!(out[2]["result"]["protocolVersion"], negotiated);
        let instructions = &out[0]["result"]["instructions"];
        assert_eq!(instructions, &out[2]["result"]["instructions"]);
        assert!(instructions.as_str().unwrap().contains("describe"));
        assert_eq!(out[1], out[6]);
        let catalog = &out[3]["result"];
        assert_eq!(catalog["tools"], out[1]["result"]["tools"]);
        assert!(catalog.get("nextCursor").is_none());
        assert!(catalog.get("cacheScope").is_none());
        assert!(catalog.get("ttlMs").is_none());
        assert_eq!(out[4]["error"]["code"], -32602);
        assert_eq!(structured(&out[5])["status"], "CHECKED");
        assert!(!json!(out).to_string().contains("private_cursor"));
    }
}

#[test]
fn model_discovery_reflects_disclosure_and_recovery_advice_never_echoes_values() {
    let invalid = [
        ("arguments", json!({"private":true})),
        ("dimensions", json!({"dimensions":["private"]})),
        ("measures", json!({"measures":["private"]})),
        (
            "where",
            json!({"where":[{"field":"private","op":"is_null"}]}),
        ),
        ("having", json!({"having":[{"field":"qty","op":"is_null"}]})),
        ("order_by", json!({"order_by":[{"field":"private"}]})),
        ("limit", json!({"limit":-1})),
        ("after", json!({"after":{"private":1}})),
    ];
    let mut calls = vec![modern(1, "tools/list", json!({}))];
    for (_, patch) in &invalid {
        let mut args = json!({"measures":["qty"]});
        args.as_object_mut()
            .unwrap()
            .extend(patch.as_object().unwrap().clone());
        calls.push(compile_model(2, args));
    }
    calls.push(compile_model(2, json!({"measures":["qty"]})));
    for details in [false, true] {
        let mut cmd = orders();
        if details {
            cmd.arg("--details");
        }
        let out = exchange(&mut cmd, transcript(&calls).as_bytes());
        assert_eq!(out.len(), calls.len());
        let tools = &out[0]["result"]["tools"];
        for (i, tool) in tools.as_array().unwrap().iter().enumerate() {
            let output = &tool["outputSchema"];
            assert_eq!(output["type"], "object");
            assert_eq!(output["additionalProperties"], false);
            assert_eq!(output["properties"].get("sql").is_some(), details && i == 1);
            assert!(output["properties"].get("document").is_none());
            assert_eq!(output["properties"].get("columns").is_some(), i == 0);
        }
        for ((key, _), response) in invalid.iter().zip(&out[1..]) {
            let report = structured(response);
            assert_eq!(response["result"]["isError"], true);
            assert_eq!(report["status"], "INVALID_ARGUMENTS");
            assert_eq!(report["argument"], *key);
            assert!(!report["hint"].as_str().unwrap().is_empty());
            assert!(report.get("sql").is_none());
            assert!(!response.to_string().contains("private"));
        }
        let verified = structured(out.last().unwrap());
        assert_eq!(verified["status"], "VERIFIED");
        assert_eq!(verified.get("sql").is_some(), details);
    }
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
        (0, -32602),
        (1, -32602),
        (4, -32600),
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

#[test]
fn offline_compilation_keeps_grants_and_cursor_checks() {
    let fixture =
        std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../examples/projects/bigquery");
    let root = std::env::temp_dir().join(format!("pietto-mcp-offline-{}", std::process::id()));
    std::fs::create_dir(&root).unwrap();
    std::fs::copy(fixture.join("pietto.toml"), root.join("pietto.toml")).unwrap();
    let src = std::fs::read_to_string(fixture.join("sales.pietto")).unwrap();
    let raw = std::fs::read_to_string(fixture.join("contract.json")).unwrap();
    for (dialect, integer, text, boolean) in [
        ("snowflake", "NUMBER(19,0)", "VARCHAR", "BOOLEAN"),
        ("bigquery", "INT64", "STRING", "BOOL"),
        ("trino", "BIGINT", "VARCHAR", "BOOLEAN"),
        ("redshift", "BIGINT", "VARCHAR", "BOOLEAN"),
    ] {
        let src = src
            .replace("bigquery.table", &format!("{dialect}.table"))
            .replace("example-project", "warehouse");
        std::fs::write(root.join("sales.pietto"),format!(
            "{src}\nmodel sales:\n    n = count()\n    gross = sum(amount)\n\nexport model sales\n"
        )).unwrap();
        let contract = raw
            .replace("example-project", "warehouse")
            .replace("bigquery", dialect)
            .replace("INT64", integer)
            .replace("STRING", text)
            .replace("BOOL", boolean);
        std::fs::write(root.join("contract.json"), contract).unwrap();
        let launch = || {
            let mut cmd = Command::new(env!("CARGO_BIN_EXE_pietto-mcp"));
            cmd.current_dir(&root).args([
                "--project",
                ".",
                "--module",
                "sales.pietto",
                "--dialect",
                dialect,
                "--contract",
                "contract.json",
            ]);
            cmd
        };
        let calls = ["check", "compile", "capabilities"]
            .map(|name| modern(1, "tools/call", json!({"name":name,"arguments":{}})));
        let out = exchange(
            launch().args(["--query", "grouped"]),
            transcript(&calls).as_bytes(),
        );
        assert_eq!(out.len(), 3);
        for (item, status) in out.iter().zip(["CHECKED", "VERIFIED", "VERIFIED"]) {
            assert_eq!(structured(item)["status"], status, "{dialect}: {item}");
            assert!(!item.to_string().contains("SELECT "));
        }

        let args = json!({
            "dimensions":["area"], "measures":["rows","gross"],
            "where":[{"field":"enabled","op":"eq","value":true}],
            "having":[{"field":"rows","op":"gt","value":0}],
            "order_by":[{"field":"area"}],"limit":3,"after":{"area":"North"}
        });
        let mut bad = args.clone();
        bad["where"][0]["field"] = json!("id");
        let tied = json!({
            "dimensions":["number","amount"],"measures":["rows"],
            "order_by":[{"field":"rows","direction":"desc","nulls":"first"},
                        {"field":"amount","nulls":"first"},{"field":"number","nulls":"first"}],
            "after":{"rows":2,"amount":null,"number":1},"limit":3
        });
        let wire = transcript(&[
            modern(1, "tools/call", json!({"name":"describe","arguments":{}})),
            compile_model(2, args),
            compile_model(3, bad),
            compile_model(4, tied),
        ]);
        let mut cmd = launch();
        cmd.args([
            "--model",
            "sales",
            "--measure",
            "rows=n",
            "--measure",
            "gross",
            "--dimension",
            "area=region",
            "--dimension",
            "enabled=active",
            "--dimension",
            "number=id",
            "--dimension",
            "amount",
        ]);
        let out = exchange(&mut cmd, wire.as_bytes());
        assert_eq!(
            structured(&out[0])["status"],
            "CHECKED",
            "{dialect}: {out:?}"
        );
        let columns = &structured(&out[0])["columns"];
        assert_eq!(columns[1]["logical_type"]["name"], "Bool");
        assert_eq!(columns[2]["nullable"], false);
        assert_eq!(
            columns[3],
            json!({"label":"amount","logical_type":{"kind":"builtin","name":"Int","parameters":null},"nullable":true})
        );
        let page = structured(&out[1]);
        assert_eq!(page["status"], "VERIFIED", "{dialect}: {page}");
        assert_eq!(
            page["measures"]["outputs"],
            json!([
                {"output":"rows","scope":"group","additive":true,"overlap_keys":[]},
                {"output":"gross","scope":"group","additive":true,"overlap_keys":[]},
            ])
        );
        assert_eq!(structured(&out[2])["status"], "INVALID_ARGUMENTS");
        for hidden in [
            "SELECT ",
            "North",
            "region",
            "contract.json",
            "sales.pietto",
        ] {
            assert!(!json!(out).to_string().contains(hidden));
        }
        let out = exchange(cmd.arg("--details"), wire.as_bytes());
        let sql = structured(&out[1])["sql"].as_str().unwrap();
        for keyword in ["WHERE ", "HAVING ", "ORDER BY ", "LIMIT 3", "SUM("] {
            assert!(sql.contains(keyword), "{dialect}: {sql}");
        }
        for i in [0, 2] {
            assert!(structured(&out[i]).get("sql").is_none());
        }
        // A tied count and NULL amount still need the last key. The warehouse
        // request test runs this grouped predicate against duplicate rows.
        let request = json!({
            "format":"pietto.request.v1","module":"sales.pietto","model":"sales",
            "dimensions":["number = id","amount"],"measures":["rows = n"],
            "having":["rows < 2 or (rows == 2 and (amount is not None or (amount is None and number > 1)))"],
            "order_by":["rows desc nulls first","amount asc nulls first","number asc nulls first"],
            "limit":3
        });
        let (_, expected) = context::compile_request(
            root.to_str().unwrap(),
            dialect,
            "contract.json",
            serde_json::to_vec(&request).unwrap(),
        )
        .unwrap();
        assert_eq!(expected["status"], "VERIFIED", "{expected}");
        assert_eq!(structured(&out[3])["sql"], expected["sql"], "{dialect}");
    }
    std::fs::remove_dir_all(root).unwrap();
}
