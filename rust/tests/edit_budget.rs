use reagent::{tool_files, workspace::Workspace};
use serde_json::json;

#[test]
fn oversized_replace_all_is_rejected_before_allocating_result() {
    #[cfg(target_os = "linux")]
    {
        const CHILD: &str = "REAGENT_EDIT_BUDGET_LIMITED_CHILD";
        if std::env::var_os(CHILD).is_none() {
            let output = std::process::Command::new(std::env::current_exe().unwrap())
                .args([
                    "--exact",
                    "oversized_replace_all_is_rejected_before_allocating_result",
                    "--nocapture",
                ])
                .env(CHILD, "1")
                .output()
                .unwrap();
            assert!(
                output.status.success(),
                "limited child failed: {}",
                String::from_utf8_lossy(&output.stderr)
            );
            return;
        }
        let limit = libc::rlimit {
            rlim_cur: 550_000 * 1024,
            rlim_max: 550_000 * 1024,
        };
        assert_eq!(unsafe { libc::setrlimit(libc::RLIMIT_AS, &limit) }, 0);
        let no_core = libc::rlimit {
            rlim_cur: 0,
            rlim_max: 0,
        };
        assert_eq!(unsafe { libc::setrlimit(libc::RLIMIT_CORE, &no_core) }, 0);
    }
    let temp = tempfile::tempdir().unwrap();
    let path = temp.path().join("dense.txt");
    let count = if cfg!(target_os = "linux") {
        999_998
    } else {
        3_000
    };
    let original = format!("x\n{}", "x".repeat(count));
    std::fs::write(&path, &original).unwrap();
    let mut ws = Workspace::open(temp.path().to_str().unwrap()).unwrap();
    tool_files::execute(
        &mut ws,
        &json!({}),
        "read_file",
        &json!({"path":"dense.txt", "max_lines":1}),
    )
    .unwrap();
    let replacement = "0123456789abcdef".repeat(32);
    let result = tool_files::execute(&mut ws, &json!({}), "edit_file", &json!({
        "path":"dense.txt", "edits":[{"old_text":"x", "new_text":replacement, "replace_all":true}]
    })).unwrap_err();
    assert_eq!(result["code"], "file_too_large");
    assert_eq!(result["effect"], "none");
    assert_eq!(std::fs::read_to_string(&path).unwrap(), original);
    let overlap = tool_files::execute(
        &mut ws,
        &json!({}),
        "edit_file",
        &json!({
            "path":"dense.txt", "edits":[
                {"old_text":"x", "new_text":replacement, "replace_all":true},
                {"old_text":"xx", "new_text":"z", "replace_all":true}
            ]
        }),
    )
    .unwrap_err();
    assert_eq!(overlap["code"], "invalid_arguments");
    assert!(overlap["message"].as_str().unwrap().contains("overlap"));
    assert_eq!(std::fs::read_to_string(&path).unwrap(), original);
    std::fs::write(temp.path().join("small.txt"), "aab").unwrap();
    tool_files::execute(
        &mut ws,
        &json!({}),
        "read_file",
        &json!({"path":"small.txt"}),
    )
    .unwrap();
    let ok = tool_files::execute(&mut ws, &json!({}), "edit_file", &json!({
        "path":"small.txt", "edits":[{"old_text":"a", "new_text":"XX", "replace_all":true}, {"old_text":"b", "new_text":""}], "append_text":"!"
    })).unwrap();
    assert_eq!(ok["ok"], true);
    assert_eq!(
        std::fs::read_to_string(temp.path().join("small.txt")).unwrap(),
        "XXXX!"
    );
}
