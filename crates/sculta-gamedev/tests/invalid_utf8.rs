//! One request that is not valid UTF-8 (a client writing in a legacy code page) gets a
//! parse error and the session carries on. It used to end the server without a reply.

use std::io::Write;
use std::process::{Command, Stdio};

#[test]
fn invalid_utf8_request_does_not_end_the_session() {
    let mut child = Command::new(env!("CARGO_BIN_EXE_sculta-gamedev"))
        .arg("--mcp")
        .env_remove("SCULTA_MCP_ROOT")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .expect("spawn sculta-gamedev");
    child
        .stdin
        .take()
        .expect("piped stdin")
        .write_all(
            b"{\"id\":1,\"method\":\"ping\",\"x\":\"\xb0\"}\n{\"id\":2,\"method\":\"ping\"}\n",
        )
        .unwrap();
    let out = child.wait_with_output().unwrap();
    let replies = String::from_utf8(out.stdout).unwrap();
    let mut lines = replies.lines();
    assert!(
        lines.next().is_some_and(|l| l.contains("-32700")),
        "{replies}"
    );
    assert!(
        lines.next().is_some_and(|l| l.contains("\"id\":2")),
        "{replies}"
    );
}
