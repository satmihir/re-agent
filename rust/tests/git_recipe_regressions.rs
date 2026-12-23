use reagent::tools::{execute, ToolState};
use serde_json::json;
use std::{collections::BTreeSet, path::Path, process::Command};

fn git(root: &Path, args: &[&str]) -> String {
    let output = Command::new("git")
        .current_dir(root)
        .args(args)
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "git {args:?}: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    String::from_utf8(output.stdout).unwrap()
}

#[test]
fn split_commits_isolates_previously_staged_files() {
    let directory = tempfile::tempdir().unwrap();
    let root = directory.path().canonicalize().unwrap();
    git(&root, &["init", "-q"]);
    git(&root, &["config", "user.name", "Test User"]);
    git(&root, &["config", "user.email", "test@example.invalid"]);
    for file in ["a.txt", "b.txt", "deleted.txt"] {
        std::fs::write(root.join(file), "original\n").unwrap();
    }
    git(&root, &["add", "--all"]);
    git(&root, &["commit", "-qm", "initial"]);
    let before = git(&root, &["rev-parse", "HEAD"]);
    for file in ["a.txt", "b.txt"] {
        std::fs::write(root.join(file), "changed\n").unwrap();
    }
    git(&root, &["add", "--", "a.txt", "b.txt"]);
    std::fs::remove_file(root.join("deleted.txt")).unwrap();
    std::fs::write(root.join("[new].txt"), "new\n").unwrap();

    let config = json!({"workspace":root,"git_do":"recipe"});
    let mut state = ToolState::new(&config).unwrap();
    let outcome = execute(
        &mut state,
        &config,
        "git_do",
        r#"{"recipe":"split_commits"}"#,
    )
    .unwrap();
    assert_eq!(outcome["ok"], true, "{outcome}");
    let range = format!("{}..HEAD", before.trim());
    let commits = git(&root, &["rev-list", &range]);
    let mut paths = BTreeSet::new();
    assert_eq!(commits.lines().count(), 4, "{commits}");
    for commit in commits.lines() {
        let names = git(
            &root,
            &["diff-tree", "--no-commit-id", "--name-only", "-r", commit],
        );
        let files: Vec<_> = names.lines().collect();
        assert_eq!(files.len(), 1, "commit {commit} contains {files:?}");
        paths.insert(files[0].to_string());
    }
    assert_eq!(
        paths,
        ["a.txt", "b.txt", "deleted.txt", "[new].txt"]
            .into_iter()
            .map(str::to_string)
            .collect()
    );
    assert!(git(&root, &["status", "--porcelain"]).is_empty());
    assert_eq!(git(&root, &["show", "HEAD:a.txt"]), "changed\n");
    assert_eq!(git(&root, &["show", "HEAD:b.txt"]), "changed\n");
    assert_eq!(git(&root, &["show", "HEAD:[new].txt"]), "new\n");
    assert!(!root.join("deleted.txt").exists());
}

#[test]
fn first_commit_recipes_verify_the_created_history() {
    for (recipe, initial, files) in [
        ("commit", false, vec!["a.txt"]),
        ("split_commits", false, vec!["a.txt", "b.txt"]),
        ("commit", true, vec!["a.txt"]),
        ("split_commits", true, vec!["a.txt", "b.txt"]),
    ] {
        let directory = tempfile::tempdir().unwrap();
        let root = directory.path().canonicalize().unwrap();
        git(&root, &["init", "-q"]);
        git(&root, &["config", "user.name", "Test User"]);
        git(&root, &["config", "user.email", "test@example.invalid"]);
        if initial {
            std::fs::write(root.join("base.txt"), "base\n").unwrap();
            git(&root, &["add", "base.txt"]);
            git(&root, &["commit", "-qm", "base"]);
        }
        for file in &files {
            std::fs::write(root.join(file), format!("{file}\n")).unwrap();
        }
        let config = json!({"workspace":root,"git_do":"recipe"});
        let mut state = ToolState::new(&config).unwrap();
        let args = json!({"recipe":recipe,"message":"Add files"}).to_string();
        let outcome = execute(&mut state, &config, "git_do", &args).unwrap();
        let expected_count = if recipe == "commit" { 1 } else { files.len() };
        assert_eq!(
            git(&root, &["rev-list", "--count", "HEAD"]).trim(),
            (expected_count + usize::from(initial)).to_string(),
            "{recipe} initial={initial}: {outcome}"
        );
        assert!(git(&root, &["status", "--porcelain"]).is_empty());
        for file in &files {
            assert_eq!(
                git(&root, &["show", &format!("HEAD:{file}")]),
                format!("{file}\n")
            );
        }
        assert_eq!(outcome["ok"], true, "{recipe} initial={initial}: {outcome}");
        assert_eq!(outcome["data"]["status"], "done");
        assert_eq!(outcome["effect"], "applied");
        assert!(outcome["data"]["checks"]
            .as_array()
            .unwrap()
            .iter()
            .all(|check| check["ok"] == true));
    }
}
