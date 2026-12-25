use serde_json::{json, Value};

use crate::harness::World;

#[test]
fn bad_input_gets_an_error_and_the_server_goes_on() {
    let world = World::new();
    let mut client = world.raw_client(&world.project, &[]);
    let hello = client.initialize("claude-code");
    assert_eq!(hello["result"]["serverInfo"]["name"], "quetzal");
    let huge = vec![b'a'; 5 * 1024 * 1024];
    let deep = "[".repeat(100_000);
    for (input, code) in [
        (&b"not json"[..], -32700),
        (&[0xff, 0xfe, 0x00][..], -32700),
        (deep.as_bytes(), -32700),
        (&huge[..], -32600),
        (br#"[{"jsonrpc":"2.0","id":1,"method":"ping"}]"#, -32600),
        (br#"{"id":1,"method":"ping"}"#, -32600),
        (br#"{"jsonrpc":"2.0","id":1,"method":"nope"}"#, -32601),
        (br#"{"jsonrpc":"2.0","id":1,"method":"tools/call"}"#, -32602),
    ] {
        client.send_raw(input);
        assert_eq!(client.read()["error"]["code"], code);
    }
    // Notifications get no answer: the next line is the ping's.
    client.send_raw(br#"{"jsonrpc":"2.0","method":"notifications/initialized"}"#);
    assert_eq!(client.request("ping", json!({}))["result"], json!({}));
    let wrong = client.err("claim_task", json!({"id":5}));
    assert!(wrong.contains("id"), "{wrong}");
    client.err("no_such_tool", json!({}));
    assert!(client.close());
}

#[test]
fn the_tools_are_listed_and_none_deletes_or_approves() {
    let world = World::new();
    let mut client = world.client();
    let reply = client.request("tools/list", Value::Null);
    let names: Vec<&str> = reply["result"]["tools"]
        .as_array()
        .unwrap()
        .iter()
        .map(|t| t["name"].as_str().unwrap())
        .collect();
    assert_eq!(
        names,
        [
            "list_tasks",
            "get_task",
            "create_tasks",
            "claim_task",
            "release_task",
            "update_task",
            "finish_task",
            "comment_task",
            "attach_to_task",
            "search_notes",
            "read_note",
            "save_plan",
            "list_canvases",
            "read_canvas",
            "create_canvas",
            "add_to_canvas",
            "log_day",
            "read_days",
        ]
    );
}
