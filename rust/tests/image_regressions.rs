use reagent::{tool_files, workspace::Workspace};
use serde_json::json;
use std::os::unix::fs::symlink;

#[test]
fn workspace_beneath_withheld_ancestor_reads_only_unwithheld_paths() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path().join(".env").join("project");
    std::fs::create_dir_all(root.join(".git")).unwrap();
    std::fs::write(root.join("note.txt"), "ordinary content\n").unwrap();
    std::fs::write(root.join(".git/secret"), "secret").unwrap();
    symlink(".git/secret", root.join("alias")).unwrap();
    let mut ws = Workspace::open(root.to_str().unwrap()).unwrap();
    let read = |ws: &mut Workspace, path: &str| {
        tool_files::execute(ws, &json!({}), "read_file", &json!({"path": path}))
    };
    let result = read(&mut ws, "note.txt").expect("ordinary workspace file must be readable");
    assert!(result.to_string().contains("ordinary content"));
    for path in [".git/secret", "alias"] {
        assert_eq!(read(&mut ws, path).unwrap_err()["code"], "invalid_path");
    }
}

#[test]
fn multi_read_omits_empty_file_when_its_metadata_exceeds_result_budget() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path();
    std::fs::write(
        root.join("full.txt"),
        format!("{}\n", "A".repeat(80)).repeat(500),
    )
    .unwrap();
    std::fs::write(root.join("empty.txt"), "").unwrap();
    std::fs::write(root.join("binary.txt"), b"abc\0z").unwrap();
    std::fs::write(root.join("invalid.txt"), b"\xff").unwrap();
    std::fs::create_dir(root.join("pipe")).unwrap();
    let mut ws = Workspace::open(root.to_str().unwrap()).unwrap();
    let result = tool_files::execute(
        &mut ws,
        &json!({}),
        "read_file",
        &json!({"paths":["full.txt", "empty.txt", "binary.txt", "invalid.txt", "pipe", "missing.txt"], "max_lines":1000}),
    ).unwrap();
    assert!(result.to_string().len() <= reagent::workspace::MAX_RESULT_BYTES);
    assert_eq!(result["data"]["omitted"], json!(["empty.txt"]));
    assert_eq!(result["data"]["files"].as_array().unwrap().len(), 1);
    assert_eq!(result["truncated"], true);
    let edit = tool_files::execute(
        &mut ws,
        &json!({}),
        "write_file",
        &json!({"path":"empty.txt", "content":"changed"}),
    );
    assert!(
        edit.is_err(),
        "an omitted file must not grant write authorization"
    );
}
