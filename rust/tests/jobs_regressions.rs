use reagent::tools::{execute, ToolState};
use serde_json::{json, Value};
use std::time::{Duration, Instant};

#[test]
fn cancellation_after_process_exit_does_not_relabel_the_completed_command() {
    let dir = tempfile::tempdir().unwrap();
    let config = json!({"workspace": dir.path(), "background_exec": true});
    let mut state = ToolState::new(&config).unwrap();
    let call = |state: &mut ToolState, name: &str, args: Value| {
        execute(state, &config, name, &args.to_string()).unwrap()
    };
    // The descendant inherits the output pipes, waits for its parent to be reaped,
    // and keeps the pipes open until the test permits EOF.
    let script = "parent=$$; (n=0; while kill -0 \"$parent\" 2>/dev/null && [ \"$n\" -lt 1000 ]; do n=$((n+1)); sleep 0.005; done; kill -0 \"$parent\" 2>/dev/null && exit 1; touch reaped || exit 1; n=0; while [ ! -f release ] && [ \"$n\" -lt 1000 ]; do n=$((n+1)); sleep 0.005; done) & echo finished; exit 0";
    let started = call(
        &mut state,
        "exec",
        json!({"command":script,"background":true,"cwd":"."}),
    );
    assert_eq!(started["ok"], true, "{started}");
    let id = started["data"]["id"].as_str().unwrap();
    let deadline = Instant::now() + Duration::from_secs(5);
    while !dir.path().join("reaped").exists() {
        assert!(Instant::now() < deadline, "parent was not reaped");
        std::thread::sleep(Duration::from_millis(1));
    }
    let cancelled = call(
        &mut state,
        "exec_job",
        json!({"operation":"cancel","id":id}),
    );
    assert_eq!(cancelled["data"]["state"], "cancelling", "{cancelled}");
    std::fs::write(dir.path().join("release"), "").unwrap();
    let deadline = Instant::now() + Duration::from_secs(5);
    let outcome = loop {
        let status = call(
            &mut state,
            "exec_job",
            json!({"operation":"status","id":id}),
        );
        if !status["data"]["outcome"].is_null() {
            break status["data"]["outcome"].clone();
        }
        assert!(Instant::now() < deadline, "job did not finish");
        std::thread::sleep(Duration::from_millis(1));
    };
    assert_eq!(outcome["data"]["exit_code"], 0, "{outcome}");
    assert_eq!(outcome["data"]["stdout"], "finished\n", "{outcome}");
    assert_eq!(outcome["code"], "ok", "{outcome}");
    assert_eq!(outcome["effect"], "applied", "{outcome}");
    assert!(outcome["data"]["termination_reason"].is_null(), "{outcome}");
}
