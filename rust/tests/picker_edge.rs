use std::io::Write;
use std::process::{Command, Stdio};

#[test]
fn model_listing_explains_carry_and_explicit_fresh_selection() {
    let dir = tempfile::tempdir().unwrap();
    let mut child = Command::new(env!("CARGO_BIN_EXE_reagent"))
        .env_clear()
        .env("PATH", "/usr/bin:/bin")
        .env("HOME", dir.path())
        .env("XDG_CACHE_HOME", dir.path().join("cache"))
        .env("NO_COLOR", "1")
        .env("OPENAI_API_KEY", "offline-test-key")
        .env("REAGENT_OPENAI_BASE_URL", "http://127.0.0.1:9")
        .args(["chat", "--model", "gpt-6-luna", "--workspace"])
        .arg(dir.path())
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    child
        .stdin
        .take()
        .unwrap()
        .write_all(b"/model\n/exit\n")
        .unwrap();
    let output = child.wait_with_output().unwrap();
    let stderr = String::from_utf8(output.stderr).unwrap();
    assert!(output.status.success(), "{stderr}");
    assert!(stderr.contains("carries conversation history"), "{stderr}");
    assert!(stderr.contains("/model <number or name> fresh"), "{stderr}");
    assert!(
        !stderr.contains("a model change starts a fresh session"),
        "{stderr}"
    );
}
