use reagent::{tool_git, workspace::Workspace};
use serde_json::json;
use std::{fs, process::Command};

#[test]
fn git_show_accepts_repository_names_ending_in_whitespace() {
    let dir = tempfile::tempdir().unwrap();
    for name in ["repo ", "repo\t", "repo\n"] {
        let root = dir.path().join(name);
        fs::create_dir(&root).unwrap();
        let git = |args: &[&str]| {
            let output = Command::new("git")
                .current_dir(&root)
                .args(args)
                .output()
                .unwrap();
            assert!(
                output.status.success(),
                "{}",
                String::from_utf8_lossy(&output.stderr)
            );
        };
        git(&["init", "-q"]);
        git(&["config", "user.name", "Test"]);
        git(&["config", "user.email", "test@example.invalid"]);
        fs::write(root.join("a.txt"), "hello\n").unwrap();
        git(&["add", "a.txt"]);
        git(&["commit", "-qm", "initial"]);
        let mut workspace = Workspace::open(root.to_str().unwrap()).unwrap();
        let result = tool_git::inspect(
            &mut workspace,
            &json!({}),
            &json!({"operation":"show", "path":"a.txt"}),
        )
        .unwrap();
        assert_eq!(result["ok"], true, "{name:?}: {result}");
        assert_eq!(result["data"]["output"], "hello\n");
    }
}

#[test]
fn git_inspect_accepts_literal_backslash_in_unix_filenames() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().canonicalize().unwrap();
    let git = |args: &[&str]| {
        let output = Command::new("git")
            .current_dir(&root)
            .args(args)
            .output()
            .unwrap();
        assert!(
            output.status.success(),
            "{}",
            String::from_utf8_lossy(&output.stderr)
        );
    };
    git(&["init", "-q"]);
    git(&["config", "user.name", "Test"]);
    git(&["config", "user.email", "test@example.invalid"]);
    fs::create_dir(root.join("dir")).unwrap();
    fs::write(root.join("dir/name.txt"), "neighbor\n").unwrap();
    fs::write(root.join("dir\\name.txt"), "before\n").unwrap();
    git(&["add", "."]);
    git(&["commit", "-qm", "initial"]);
    fs::write(root.join("dir\\name.txt"), "after\n").unwrap();
    git(&["add", "."]);
    git(&["commit", "-qm", "change backslash"]);
    let mut ws = Workspace::open(root.to_str().unwrap()).unwrap();
    let mut call = |args| tool_git::inspect(&mut ws, &json!({}), &args).unwrap();
    let show = call(json!({"operation":"show", "rev":"HEAD~1", "path":"dir\\name.txt"}));
    assert_eq!(show["ok"], true, "{show}");
    assert_eq!(show["data"]["output"], "before\n");
    let diff =
        call(json!({"operation":"diff", "from":"HEAD~1", "to":"HEAD", "paths":["dir\\name.txt"]}));
    assert_eq!(diff["ok"], true, "{diff}");
    let patch = diff["data"]["output"].as_str().unwrap();
    assert!(patch.contains("-before\n+after\n"), "{patch}");
    assert!(!patch.contains("neighbor"), "{patch}");
    let log = call(json!({"operation":"log", "paths":["dir\\name.txt"]}));
    assert_eq!(log["ok"], true, "{log}");
    assert!(log["data"]["output"]
        .as_str()
        .unwrap()
        .contains("change backslash"));
    fs::write(root.join("dir\\name.txt"), "worktree\n").unwrap();
    let status = call(json!({"operation":"status", "paths":["dir\\name.txt"]}));
    assert_eq!(status["ok"], true, "{status}");
    assert!(
        status["data"]["output"]
            .as_str()
            .unwrap()
            .contains("unstaged modified"),
        "{status}"
    );
    let blocked = call(json!({"operation":"show", "path":"../outside"}));
    assert_eq!(blocked["code"], "invalid_path");
}
