//! `pietto lsp` through the `pietto` bin: a closed standard output ends the session with status 1
//! (`docs/spec/lsp-diagnostics-v1.md`), as it does in the wheel.

use std::io::Write as _;
use std::process::{Command, Stdio};

#[test]
fn a_closed_output_ends_the_session_with_status_1() {
    let mut server = Command::new(env!("CARGO_BIN_EXE_pietto"))
        .arg("lsp")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .expect("pietto runs");
    drop(server.stdout.take());
    let body = r#"{"jsonrpc":"2.0","id":1,"method":"initialize","params":{}}"#;
    let mut stdin = server.stdin.take().expect("a pipe");
    write!(stdin, "Content-Length: {}\r\n\r\n{body}", body.len()).expect("a request");
    // The input stays open: only the output ends the session.
    assert_eq!(server.wait().expect("an end").code(), Some(1));
}
