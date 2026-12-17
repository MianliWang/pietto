//! Read-only MCP over a single local stdio session. Only the launcher
//! chooses the project, query and disclosure policy.
#![forbid(unsafe_code)]
#![cfg_attr(
    not(test),
    deny(clippy::panic, clippy::unwrap_used, clippy::expect_used)
)]

use pietto_review::{context, input};
use serde_json::{Value, json};
use std::collections::{BTreeSet, VecDeque};
use std::io::{self, BufRead, Read, Write};
use std::process::ExitCode;
use std::time::{Duration, Instant};

const USAGE: &str = "pietto-mcp --project DIR --module FILE --query NAME --dialect postgres|mysql|duckdb|sqlite --contract FILE [--details]";
const VERSION: &str = "2025-11-25";
const INPUT_LIMIT: usize = 64 * 1024;
const OUTPUT_LIMIT: usize = 4 * 1024 * 1024;
const MAX_IDS: usize = 4096;
const CALLS_PER_MINUTE: usize = 60;

#[derive(Default)]
struct Target {
    project: String,
    module: String,
    query: String,
    dialect: String,
    contract: String,
    details: bool,
}

impl Target {
    fn parse(mut args: impl Iterator<Item = std::ffi::OsString>) -> Option<Self> {
        let mut target = Self::default();
        while let Some(arg) = args.next() {
            let field = match arg.to_str()? {
                "--project" => &mut target.project,
                "--module" => &mut target.module,
                "--query" => &mut target.query,
                "--dialect" => &mut target.dialect,
                "--contract" => &mut target.contract,
                "--details" if !target.details => {
                    target.details = true;
                    continue;
                }
                _ => return None,
            };
            let value = args.next()?.into_string().ok()?;
            if !field.is_empty() || value.is_empty() || value.starts_with('-') {
                return None;
            }
            *field = value;
        }
        context::valid_target(
            &target.project,
            &target.module,
            &target.query,
            &target.dialect,
            &target.contract,
        )
        .then_some(target)
    }

    fn tool(&self, name: &str, description: &str) -> Value {
        let disclosure = if self.details {
            "Returns the complete CLI JSON, which can include source locations, names, SQL and literals."
        } else {
            "Returns a diagnostic summary without names, paths or SQL."
        };
        json!({
            "name": name,
            "description": format!("{description} {disclosure} Takes no arguments. Never executes SQL."),
            "inputSchema": {"type":"object","properties":{},"additionalProperties":false},
            "annotations": {"readOnlyHint":true,"openWorldHint":false}
        })
    }
}

type Fault = (i64, &'static str);
const MALFORMED: Fault = (-32700, "Parse error");
const INVALID: Fault = (-32600, "Invalid request");
const PARAMS: Fault = (-32602, "Invalid params");

fn failure(id: Option<&Value>, (code, message): Fault) -> Value {
    let mut error = json!({"jsonrpc":"2.0","error":{"code":code,"message":message}});
    if let Some(id) = id {
        error["id"] = id.clone();
    }
    error
}

fn tool_result(mut report: Value) -> Value {
    let success = matches!(report["status"].as_str(), Some("CHECKED" | "VERIFIED"));
    for key in ["execution", "result_reading"] {
        report[key] = json!({"limitation":"unknown"});
    }
    json!({
        "isError": !success,
        "content":[{"type":"text","text":report.to_string()}],
        "structuredContent":report
    })
}

fn id_type(id: &Value) -> bool {
    id.is_i64() || id.is_u64() || id.is_string()
}

// Standard metadata is opaque to Pietto. It never controls tool inputs.
fn accepts(params: &Value, fields: &[&str]) -> bool {
    params.as_object().is_some_and(|map| {
        map.keys()
            .all(|k| k == "_meta" || fields.contains(&k.as_str()))
    }) && params
        .get("_meta")
        .is_none_or(|meta| meta.is_object() && meta.get("progressToken").is_none_or(id_type))
}

#[derive(Default, PartialEq)]
enum Phase {
    #[default]
    New,
    Waiting,
    Ready,
}

#[derive(Default)]
struct Session {
    phase: Phase,
    ids: BTreeSet<String>,
    calls: VecDeque<Instant>,
}

impl Session {
    fn admit_call(&mut self, now: Instant) -> bool {
        while self
            .calls
            .front()
            .is_some_and(|t| now.duration_since(*t) >= Duration::from_secs(60))
        {
            self.calls.pop_front();
        }
        if self.calls.len() >= CALLS_PER_MINUTE {
            return false;
        }
        self.calls.push_back(now);
        true
    }

    fn message(&mut self, target: &Target, bytes: &[u8]) -> Option<Value> {
        let Ok(request) = input::parse(bytes) else {
            return Some(failure(None, MALFORMED));
        };
        let id = request.get("id");
        if id.is_some_and(|v| !id_type(v)) {
            return Some(failure(None, INVALID));
        }
        if id.and_then(Value::as_str).is_some_and(|s| s.len() > 256) {
            return Some(failure(id, INVALID));
        }
        let Some(method) = request["method"].as_str() else {
            return Some(failure(id, INVALID));
        };
        let envelope = request["jsonrpc"] == "2.0"
            && request.as_object().is_some_and(|obj| {
                obj.keys()
                    .all(|key| matches!(key.as_str(), "jsonrpc" | "method" | "id" | "params"))
            });
        let empty = json!({});
        let params = request.get("params").unwrap_or(&empty);
        let Some(id) = id else {
            if !envelope {
                return Some(failure(None, INVALID));
            }
            // A notification never invokes a tool and never receives a reply.
            if method == "notifications/initialized"
                && self.phase == Phase::Waiting
                && accepts(params, &[])
            {
                self.phase = Phase::Ready;
            }
            return None;
        };
        if !self.ids.insert(id.to_string()) || !envelope {
            return Some(failure(Some(id), INVALID));
        }
        Some(match self.request(target, method, params) {
            Ok(result) => json!({"jsonrpc":"2.0","id":id,"result":result}),
            Err(error) => failure(Some(id), error),
        })
    }

    fn request(&mut self, target: &Target, method: &str, params: &Value) -> Result<Value, Fault> {
        match method {
            "initialize" if self.phase == Phase::New => {
                if !accepts(params, &["protocolVersion", "capabilities", "clientInfo"])
                    || params["protocolVersion"].as_str().is_none_or(str::is_empty)
                    || !params["capabilities"].is_object()
                    || !params["clientInfo"]["name"].is_string()
                    || !params["clientInfo"]["version"].is_string()
                {
                    return Err(PARAMS);
                }
                self.phase = Phase::Waiting;
                // Offer our supported version even when the client proposed a different one.
                Ok(json!({
                    "protocolVersion": VERSION,
                    "capabilities": {"tools":{}},
                    "serverInfo": {"name":"pietto-mcp","version": env!("CARGO_PKG_VERSION")}
                }))
            }
            "initialize" | "notifications/initialized" => Err(INVALID),
            "ping" if self.phase != Phase::New => {
                accepts(params, &[]).then(|| json!({})).ok_or(PARAMS)
            }
            _ if self.phase != Phase::Ready => Err((-32002, "Not initialized")),
            "tools/list" => {
                if !accepts(params, &[]) {
                    return Err(PARAMS);
                }
                Ok(json!({"tools":[
                    target.tool("check","Check the entire project selected at startup."),
                    target.tool("compile","Compile the query selected at startup for its fixed dialect.")
                ]}))
            }
            "tools/call" => {
                if !accepts(params, &["name", "arguments"]) {
                    return Err(PARAMS);
                }
                let name = params["name"].as_str().ok_or(PARAMS)?;
                if !matches!(name, "check" | "compile") {
                    return Err((-32602, "Unknown tool"));
                }
                if let Some(arguments) = params.get("arguments")
                    && !arguments.as_object().ok_or(PARAMS)?.is_empty()
                {
                    return Ok(tool_result(json!({"status":"INVALID_ARGUMENTS"})));
                }
                if !self.admit_call(Instant::now()) {
                    return Ok(tool_result(json!({"status":"RATE_LIMITED"})));
                }
                Ok(tool_result(context::report(
                    name,
                    &target.project,
                    &target.module,
                    &target.query,
                    &target.dialect,
                    &target.contract,
                    target.details,
                )))
            }
            _ => Err((-32601, "Method not found")),
        }
    }
}

fn send(writer: &mut impl Write, response: &Value) -> io::Result<()> {
    let mut encoded = serde_json::to_vec(response)?;
    if encoded.len() >= OUTPUT_LIMIT {
        encoded = serde_json::to_vec(&failure(
            response.get("id"),
            (-32603, "Response exceeds limit"),
        ))?;
    }
    encoded.push(b'\n');
    writer.write_all(&encoded)?;
    writer.flush()
}

fn serve(target: &Target, mut reader: impl BufRead, mut writer: impl Write) -> io::Result<()> {
    let mut session = Session::default();
    let mut line = Vec::new();
    while session.ids.len() < MAX_IDS {
        line.clear();
        let n = (&mut reader)
            .take((INPUT_LIMIT + 1) as u64)
            .read_until(b'\n', &mut line)?;
        if n == 0 {
            break;
        }
        if n > INPUT_LIMIT || !line.ends_with(b"\n") {
            // Never treat the remainder of an oversized frame as another request.
            return send(&mut writer, &failure(None, MALFORMED));
        }
        if let Some(response) = session.message(target, &line) {
            send(&mut writer, &response)?;
        }
    }
    Ok(())
}

fn main() -> ExitCode {
    // Keep panic payloads and host paths out of client logs. A panic still
    // terminates this process and requires a new session.
    std::panic::set_hook(Box::new(|_| {
        let _ = writeln!(io::stderr(), "pietto-mcp stopped after an internal error");
    }));
    let mut args = std::env::args_os().skip(1).peekable();
    if args.peek().is_some_and(|arg| arg == "--help") && args.len() == 1 {
        eprintln!("{USAGE}");
        return ExitCode::SUCCESS;
    }
    let Some(target) = Target::parse(args) else {
        eprintln!("Invalid startup arguments. {USAGE}");
        return ExitCode::from(2);
    };
    match serve(&target, io::stdin().lock(), io::stdout().lock()) {
        Ok(()) => ExitCode::SUCCESS,
        Err(_) => ExitCode::FAILURE,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn oversized_and_unterminated_frames_never_dispatch_a_suffix() {
        let ping = br#"{"jsonrpc":"2.0","method":"ping","id":5}"#;
        for prefix in [0, INPUT_LIMIT] {
            let mut input = vec![b' '; prefix];
            input.extend_from_slice(ping);
            if prefix != 0 {
                input.push(b'\n');
                input.extend_from_slice(ping);
                input.push(b'\n');
            }
            let mut out = Vec::new();
            serve(&Target::default(), &input[..], &mut out).unwrap();
            assert_eq!(input::parse(&out).unwrap(), failure(None, MALFORMED));
        }
        let mut out = Vec::new();
        send(&mut out, &json!({"id":5,"result":"x".repeat(OUTPUT_LIMIT)})).unwrap();
        let failed = input::parse(&out).unwrap();
        assert_eq!(failed["id"], 5);
        assert_eq!(failed["error"]["code"], -32603);
        assert!(failed.get("result").is_none());
    }

    #[test]
    fn rate_limit_blocks_dispatch_and_an_expired_slot_can_be_reused() {
        let mut session = Session {
            phase: Phase::Ready,
            ..Default::default()
        };
        let start = Instant::now();
        for _ in 0..CALLS_PER_MINUTE {
            assert!(session.admit_call(start));
        }
        let target = Target::default();
        let params = json!({"name":"check"});
        let response = session.request(&target, "tools/call", &params).unwrap();
        assert_eq!(response["isError"], true);
        assert_eq!(response["structuredContent"]["status"], "RATE_LIMITED");
        assert!(session.admit_call(start + Duration::from_secs(60)));
        assert_eq!(session.calls.len(), 1);
    }
}
