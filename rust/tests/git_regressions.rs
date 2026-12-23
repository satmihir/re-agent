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
