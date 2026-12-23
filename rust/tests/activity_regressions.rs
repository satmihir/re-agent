use serde_json::{json, Value};
use std::process::Command;

#[test]
fn batch_read_activity_counts_returned_files_and_reports_partial_failures() {
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(dir.path().join("first.txt"), "alpha\n").unwrap();
    std::fs::write(dir.path().join("second.txt"), "beta\n").unwrap();
    let call = |id, arguments: Value| json!({"blocks":[{"kind":"tool_call","call":{"call_id":id,"name":"read_file","arguments":arguments.to_string()}}]});
    let script = json!([
        call("one", json!({"paths":["first.txt","second.txt","missing.txt"]})),
        call("two", json!({"paths":["second.txt","missing2.txt"]})),
        {"blocks":[{"kind":"text","text":"Done"}]}
    ]);
    let script_path = dir.path().join("script.json");
    let trace = dir.path().join("trace.jsonl");
    std::fs::write(&script_path, script.to_string()).unwrap();
    let output = Command::new(env!("CARGO_BIN_EXE_reagent"))
        .current_dir(dir.path())
        .env("HOME", dir.path())
        .env("XDG_CACHE_HOME", dir.path().join("cache"))
        .env("NO_COLOR", "1")
        .args(["run", "--scripted"])
        .arg(&script_path)
        .arg("--trace-file")
        .arg(&trace)
        .arg("Read the files")
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    let events: Vec<Value> = std::fs::read_to_string(trace)
        .unwrap()
        .lines()
        .map(|line| serde_json::from_str(line).unwrap())
        .collect();
    let results: Vec<_> = events
        .iter()
        .filter(|e| e["type"] == "tool.finished")
        .collect();
    assert_eq!(
        results[0]["data"]["outcome"]["data"]["files"]
            .as_array()
            .unwrap()
            .len(),
        2
    );
    assert_eq!(
        results[0]["data"]["outcome"]["data"]["errors"]
            .as_array()
            .unwrap()
            .len(),
        1
    );
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(stderr.contains("read 2 files"), "{stderr}");
    assert_eq!(stderr.matches("1 failed").count(), 2, "{stderr}");
}
