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
