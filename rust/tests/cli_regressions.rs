use std::process::Command;

#[test]
fn missing_value_does_not_swallow_read_only_flag() {
    let root = tempfile::tempdir().unwrap();
    for args in [
        vec![
            "run",
            "--trace-file",
            "--read-only",
            "--show-context",
            "task",
        ],
        vec![
            "run",
            "--trace-file",
            "-read-only",
            "--show-context",
            "task",
        ],
        vec!["run", "--trace-file", "--", "task"],
    ] {
        let output = Command::new(env!("CARGO_BIN_EXE_reagent"))
            .env_clear()
            .env("HOME", root.path())
            .env("PATH", "/usr/bin:/bin")
            .current_dir(root.path())
            .args(&args)
            .output()
            .unwrap();
        assert_eq!(
            output.status.code(),
            Some(2),
            "{args:?}: {}",
            String::from_utf8_lossy(&output.stderr)
        );
        assert!(String::from_utf8_lossy(&output.stderr).contains("--trace-file requires"));
        assert!(output.stdout.is_empty());
    }
    let output = Command::new(env!("CARGO_BIN_EXE_reagent"))
        .env_clear()
        .env("HOME", root.path())
        .env("PATH", "/usr/bin:/bin")
        .current_dir(root.path())
        .args([
            "run",
            "--trace-file=--read-only",
            "--read-only",
            "--show-context",
            "task",
        ])
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    let preview = String::from_utf8_lossy(&output.stdout);
    assert!(!preview.contains("\"name\":\"write_file\""));
}
