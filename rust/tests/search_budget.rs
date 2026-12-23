use reagent::{tool_files, workspace::Workspace};
use serde_json::json;

#[test]
fn dense_search_stops_at_the_result_budget_without_exhausting_memory() {
    #[cfg(target_os = "linux")]
    {
        const CHILD: &str = "REAGENT_DENSE_SEARCH_LIMITED_CHILD";
        if std::env::var_os(CHILD).is_none() {
            let output = std::process::Command::new(std::env::current_exe().unwrap())
                .args([
                    "--exact",
                    "dense_search_stops_at_the_result_budget_without_exhausting_memory",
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
            rlim_cur: 350_000 * 1024,
            rlim_max: 350_000 * 1024,
        };
        assert_eq!(unsafe { libc::setrlimit(libc::RLIMIT_AS, &limit) }, 0);
        let no_core = libc::rlimit {
            rlim_cur: 0,
            rlim_max: 0,
        };
        assert_eq!(unsafe { libc::setrlimit(libc::RLIMIT_CORE, &no_core) }, 0);
    }
    let temp = tempfile::tempdir().unwrap();
    std::fs::write(temp.path().join("dense.txt"), "x\n".repeat(500_000)).unwrap();
    std::fs::write(
        temp.path().join("later.txt"),
        format!("x{}", "y".repeat(2000)),
    )
    .unwrap();
    let mut ws = Workspace::open(temp.path().to_str().unwrap()).unwrap();
    let call = |ws: &mut Workspace, args| {
        tool_files::execute(ws, &json!({}), "search_text", &args).unwrap()
    };
    let limited = call(
        &mut ws,
        json!({"paths":["dense.txt", "later.txt"], "query":"x", "max_results":10}),
    );
    assert_eq!(limited["data"]["matches"].as_array().unwrap().len(), 10);
    assert_eq!(limited["data"]["stop_reason"], "max_results");
    let result = call(
        &mut ws,
        json!({"paths":["dense.txt", "later.txt"], "query":"x"}),
    );
    assert_eq!(result["data"]["complete"], false);
    assert_eq!(result["data"]["stop_reason"], "result_bytes");
    assert_eq!(result["data"]["files_scanned"], 1);
    assert_eq!(result["data"]["bytes_scanned"], 1_000_000);
    assert_eq!(result["truncated"], true);
    assert!(result.to_string().len() <= reagent::workspace::MAX_RESULT_BYTES);
    let matches = result["data"]["matches"].as_array().unwrap();
    assert!(!matches.is_empty());
    assert!(matches
        .iter()
        .enumerate()
        .all(|(i, m)| m["path"] == "dense.txt" && m["line"] == i + 1));
    assert!(tool_files::execute(
        &mut ws,
        &json!({}),
        "edit_file",
        &json!({"path":"later.txt", "old_text":"x", "new_text":"z"})
    )
    .is_err());
}
