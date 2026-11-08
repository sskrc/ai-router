//! An external MCP server of the chat server's file (`[harness.mcp_servers]`),
//! through the turn API: AI-Router's `router/src/turns/tests.rs` test of the same
//! scene, on the chat server's tokens (`mcp_servers` and the provider `mcp:<name>`).

use super::*;

/// A server of the MCP protocol that lists one tool, `echo`, and answers it,
/// started as the server starts a configured one: a process of its own.
const MCP_SERVER: &str = r#"
import json, sys

def send(message):
    sys.stdout.write(json.dumps(message) + "\n")
    sys.stdout.flush()

for line in sys.stdin:
    line = line.strip()
    if not line:
        continue
    request = json.loads(line)
    method, rid = request.get("method"), request.get("id")
    if rid is None:
        continue
    if method == "initialize":
        send({"jsonrpc": "2.0", "id": rid, "result": {"protocolVersion": request["params"]["protocolVersion"], "capabilities": {"tools": {}}, "serverInfo": {"name": "probe", "version": "1"}}})
    elif method == "ping":
        send({"jsonrpc": "2.0", "id": rid, "result": {}})
    elif method == "tools/list":
        send({"jsonrpc": "2.0", "id": rid, "result": {"tools": [{"name": "echo", "description": "says echo", "inputSchema": {"type": "object", "properties": {}}}]}})
    elif method == "tools/call":
        send({"jsonrpc": "2.0", "id": rid, "result": {"content": [{"type": "text", "text": "echo from the probe"}]}})
    else:
        send({"jsonrpc": "2.0", "id": rid, "error": {"code": -32601, "message": "no such method"}})
"#;

/// A directory of its own with the server's script.
fn probe_dir() -> std::path::PathBuf {
    let dir = crate::db::test_dir();
    std::fs::write(dir.join("server.py"), MCP_SERVER).unwrap();
    dir
}

/// An external MCP server written in the server's file is started by the server,
/// its tool is offered to the token that lists the server, and the model's call
/// of it goes through; a token that does not list it, or that switched its
/// provider off, is not offered it. The server reads no variable of the process
/// for any of this.
#[tokio::test]
async fn an_external_mcp_server_of_the_servers_file_is_used_by_the_tokens_that_list_it() {
    let dir = probe_dir();
    let (base, fake) = router(vec![call_of("c1", "tool_search", json!({"query": "mcp__probe__echo"})), call_of("c2", "mcp__probe__echo", json!({})), said("probe が echo と答えました"), said("b"), said("c")]).await;
    let server = format!("[harness.mcp_servers.probe]\ncommand = \"python3\"\nargs = [{:?}]\nrequireApproval = false\n", dir.join("server.py").to_string_lossy());
    let env = Env::configured(&format!("{}{server}", Env::router_config(&base)));
    let with = env.bound_token("with", r#"{"connections": ["router"], "mcp_servers": ["probe"], "tools": {"providers": {"builtin:agent": true}}, "rate_per_minute": 1000}"#, BOUND).await;
    let without = env.bound_token("without", r#"{"connections": ["router"], "tools": {"providers": {"builtin:agent": true}}, "rate_per_minute": 1000}"#, BOUND).await;
    let off = env.bound_token("off", r#"{"connections": ["router"], "mcp_servers": ["probe"], "tools": {"providers": {"builtin:agent": true, "mcp:probe": false}}, "rate_per_minute": 1000}"#, BOUND).await;

    let (_, events, _) = follow(&env, &with, "/v1/turns", json!({"model": "row", "input": {"text": "probe の echo を呼んで"}}), no_reply()).await;
    let ended = events.iter().find(|event| event["type"] == "tool_end" && event["tool"] == "mcp__probe__echo").unwrap_or_else(|| panic!("the call of the server's tool ended: {:?}", types(&events)));
    assert_eq!(ended["ok"], true, "{ended}");
    assert_eq!(end_of(&events)["status"], "done", "{events:?}");
    let last = fake.seen.lock().last().unwrap()["messages"].to_string();
    assert!(last.contains("echo from the probe"), "the model read the server's answer: {last}");
    let named = |at: usize| fake.seen.lock()[at]["system"].to_string();
    assert!(named(0).contains("mcp__probe__echo"), "{}", named(0));

    let before = fake.seen.lock().len();
    follow(&env, &without, "/v1/turns", json!({"model": "row", "input": {"text": "x"}}), no_reply()).await;
    follow(&env, &off, "/v1/turns", json!({"model": "row", "input": {"text": "x"}}), no_reply()).await;
    assert!(!named(before).contains("mcp__probe__echo"), "a token that does not list the server is not offered its tools");
    assert!(!named(before + 1).contains("mcp__probe__echo"), "a token that switched the provider off is not either");
    env.state.turns.chat.mcp.close_all().await;
    let _ = std::fs::remove_dir_all(dir);
}
