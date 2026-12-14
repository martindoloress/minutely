//! Talks to the built `minutely-mcp` the way Claude Desktop does: JSON-RPC
//! lines on stdin and stdout, against a made-up home folder.

use std::io::{BufRead, BufReader, Write};
use std::process::{Command, Stdio};

use serde_json::{Value, json};

#[test]
fn answers_over_stdio() {
    let home = tempfile::tempdir().unwrap();
    let support = home.path().join("Library/Application Support/Minutely");
    let session = support.join("sessions/2026-12-10_140000");
    let notes = home.path().join("notes");
    std::fs::create_dir_all(&session).unwrap();
    std::fs::create_dir_all(&notes).unwrap();
    std::fs::write(session.join("transcript.txt"), "[00:00:01] Others: the zeppelin is ready\n").unwrap();
    std::fs::write(
        notes.join("2026-12-10 1400 Zeppelin launch.md"),
        format!("---\nsession: \"{}\"\n---\n\n# Zeppelin launch\n\n- It launches Friday\n", session.display()),
    )
    .unwrap();

    let mut child = Command::new(env!("CARGO_BIN_EXE_minutely-mcp"))
        .env("HOME", home.path())
        .env("MINUTELY_NOTES_DIR", &notes)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::inherit())
        .spawn()
        .unwrap();
    let mut stdin = child.stdin.take().unwrap();
    let mut stdout = BufReader::new(child.stdout.take().unwrap());
    let mut send = |v: Value| writeln!(stdin, "{v}").unwrap();
    let mut recv = || {
        let mut line = String::new();
        stdout.read_line(&mut line).unwrap();
        serde_json::from_str::<Value>(&line).unwrap_or_else(|e| panic!("{e}: {line:?}"))
    };

    send(json!({"jsonrpc": "2.0", "id": 1, "method": "initialize", "params": {
        "protocolVersion": "2025-06-18", "capabilities": {}, "clientInfo": {"name": "test", "version": "0"}}}));
    let init = recv();
    assert_eq!(init["result"]["serverInfo"]["name"], "minutely-mcp", "{init}");
    assert!(init["result"]["instructions"].as_str().unwrap().contains("search_meetings"));
    send(json!({"jsonrpc": "2.0", "method": "notifications/initialized"}));

    send(json!({"jsonrpc": "2.0", "id": 2, "method": "tools/list"}));
    let list = recv();
    let mut names: Vec<&str> = list["result"]["tools"].as_array().unwrap().iter().map(|t| t["name"].as_str().unwrap()).collect();
    names.sort();
    assert_eq!(names, ["get_meeting", "list_meetings", "search_meetings"], "{list}");

    let mut call = |id: u64, name: &str, args: Value| {
        send(json!({"jsonrpc": "2.0", "id": id, "method": "tools/call", "params": {"name": name, "arguments": args}}));
        let r = recv();
        let text = r["result"]["content"][0]["text"].as_str().unwrap_or_else(|| panic!("{r}")).to_string();
        (r["result"]["isError"] == json!(true), text)
    };

    let (err, text) = call(3, "list_meetings", json!({"from": "2026-12-01"}));
    assert!(!err && text.contains("Zeppelin launch · id 2026-12-10_140000"), "{text}");

    let (err, text) = call(4, "search_meetings", json!({"query": "zeppelin"}));
    assert!(!err && text.contains("1 meeting matches"), "{text}");

    let (err, text) = call(5, "get_meeting", json!({"id": "2026-12-10_140000", "include_transcript": true}));
    assert!(!err && text.contains("It launches Friday") && text.contains("the zeppelin is ready"), "{text}");

    let (err, text) = call(6, "get_meeting", json!({"id": "../../etc"}));
    assert!(err && text.starts_with("No meeting with the id"), "{text}");

    drop(stdin);
    assert!(child.wait().unwrap().success());
    // The search index went to the made-up home, not the real one.
    assert!(support.join("index.sqlite").exists());
}
