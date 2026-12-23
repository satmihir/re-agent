use reagent::tools::{execute, ToolState};
use serde_json::json;

#[cfg(unix)]
#[test]
fn recursive_search_skips_non_utf8_paths_without_aliasing_other_files() {
    use std::{ffi::OsString, fs, os::unix::ffi::OsStringExt};
    let unsupported = |e: &std::io::Error| {
        cfg!(target_os = "macos")
            && matches!(e.raw_os_error(), Some(libc::EINVAL) | Some(libc::EILSEQ))
    };
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    if let Err(e) = fs::write(
        root.join(OsString::from_vec(b"bad-\xff.txt".to_vec())),
        "needle\n",
    ) {
        if unsupported(&e) {
            return;
        }
        panic!("failed to create native filename: {e}");
    }
    fs::write(root.join("bad-�.txt"), "unrelated\n").unwrap();
    let native_dir = root.join(OsString::from_vec(b"nested-\xff".to_vec()));
    if let Err(e) = fs::create_dir(&native_dir) {
        if unsupported(&e) {
            return;
        }
        panic!("failed to create native directory: {e}");
    }
    fs::write(native_dir.join("file.txt"), "needle\n").unwrap();
    fs::create_dir(root.join("nested-�")).unwrap();
    fs::write(root.join("nested-�/file.txt"), "unrelated\n").unwrap();
    fs::write(root.join("valid-λ.txt"), "needle\n").unwrap();

    let config = json!({"workspace": root});
    let mut state = ToolState::new(&config).unwrap();
    let result = execute(
        &mut state,
        &config,
        "search_text",
        r#"{"path":".","query":"needle"}"#,
    )
    .unwrap();
    assert_eq!(result["ok"], true, "{result}");
    let matches = result["data"]["matches"].as_array().unwrap();
    assert_eq!(matches.len(), 1, "{result}");
    assert_eq!(matches[0]["path"], "valid-λ.txt");
    assert_eq!(result["data"]["skipped_files"], 2, "{result}");
    assert_eq!(result["data"]["complete"], false, "{result}");
}
