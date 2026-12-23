use std::process::Command;

#[test]
fn response_script_requires_one_complete_json_document_before_executing_tools() {
    let script = br#"[{"blocks":[{"kind":"tool_call","call":{"call_id":"write","name":"write_file","arguments":"{\"path\":\"proof.txt\",\"content\":\"applied\"}"}}]},{"blocks":[{"kind":"text","text":"done"}]}]"#;
    for (suffix, valid) in [
        (b"".as_slice(), true),
        (b" \t\r\n".as_slice(), true),
        (b" junk".as_slice(), false),
        (b" // comment".as_slice(), false),
        (b" []".as_slice(), false),
        (b" \xff".as_slice(), false),
    ] {
        let root = tempfile::tempdir().unwrap();
        let path = root.path().join("responses.json");
        let mut bytes = script.to_vec();
        bytes.extend_from_slice(suffix);
        std::fs::write(&path, bytes).unwrap();
        let output = Command::new(env!("CARGO_BIN_EXE_reagent"))
            .env_clear()
            .env("PATH", "/usr/bin:/bin")
            .env("HOME", root.path())
            .env("XDG_CACHE_HOME", root.path().join("cache"))
            .env("NO_COLOR", "1")
            .args(["run", "--workspace"])
            .arg(root.path())
            .arg("--scripted")
            .arg(&path)
            .arg("execute the recorded response")
            .output()
            .unwrap();
        let stderr = String::from_utf8_lossy(&output.stderr);
        assert_eq!(
            output.status.success(),
            valid,
            "suffix {suffix:?}: {stderr}"
        );
        assert_eq!(
            root.path().join("proof.txt").exists(),
            valid,
            "suffix {suffix:?}: {stderr}"
        );
        if valid {
            assert_eq!(
                std::fs::read(root.path().join("proof.txt")).unwrap(),
                b"applied"
            );
            assert_eq!(output.stdout, b"done\n");
        } else {
            assert!(
                stderr.contains("parse script"),
                "suffix {suffix:?}: {stderr}"
            );
        }
    }
}
