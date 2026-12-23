use reagent::tools::{self, ToolState};
use serde_json::{json, Value};
use std::process::Command;

#[test]
fn export_uses_the_same_report_argument_decoding_as_the_tool() {
    let dir = tempfile::tempdir().unwrap();
    let config = json!({"workspace":dir.path().to_str().unwrap(),"report_friction":true});
    let mut state = ToolState::new(&config).unwrap();
    let arguments = r#"{"CATEGORY":"other","SUMMARY":"kept valid report","summary":null,"details":"explained"}"#;
    let outcome = tools::execute(&mut state, &config, "report_friction", arguments).unwrap();
    assert_eq!(outcome["ok"], true, "{outcome}");
    assert_eq!(outcome["data"]["recorded"], true);
    let events = [
        json!({"schema_version":1,"seq":1,"session_id":"s","run_id":"r","type":"run.started","data":{"prompt":"test"}}),
        json!({"schema_version":1,"seq":2,"session_id":"s","run_id":"r","step":1,"type":"model.accepted","data":{"blocks":[{"kind":"tool_call","call":{"call_id":"dup","name":"report_friction","arguments":arguments}}]}}),
        json!({"schema_version":1,"seq":3,"session_id":"s","run_id":"r","step":1,"type":"tool.finished","data":{"call_id":"dup","name":"report_friction","outcome":outcome}}),
    ];
    let trace = dir.path().join("trace.jsonl");
    std::fs::write(
        &trace,
        events.iter().map(|v| format!("{v}\n")).collect::<String>(),
    )
    .unwrap();
    let output = Command::new(env!("CARGO_BIN_EXE_reagent"))
        .env("HOME", dir.path())
        .env("XDG_CACHE_HOME", dir.path().join("cache"))
        .args([
            "friction-export",
            "--destination",
            "s3://offline-bucket/friction/",
            "--once",
            "--dry-run",
            "--trace-file",
        ])
        .arg(trace)
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    let row: Value = serde_json::from_slice(&output.stdout).unwrap();
    assert_eq!(row["record"]["recorded"], true);
    assert_eq!(row["record"]["category"], "other");
    assert_eq!(row["record"]["summary"], "kept valid report");
    assert_eq!(row["record"]["details"], "explained");
}
