use std::process::Command;

#[test]
fn failed_checkpoint_load_does_not_block_a_later_resume() {
    const CHILD: &str = "REAGENT_FAILED_LOAD_CHILD";
    if std::env::var_os(CHILD).is_none() {
        let root = tempfile::tempdir().unwrap();
        let output = Command::new(std::env::current_exe().unwrap())
            .args([
                "--exact",
                "failed_checkpoint_load_does_not_block_a_later_resume",
                "--nocapture",
            ])
            .env(CHILD, "1")
            .env("HOME", root.path())
            .env("XDG_CACHE_HOME", root.path().join("cache"))
            .output()
            .unwrap();
        assert!(
            output.status.success(),
            "{}{}",
            String::from_utf8_lossy(&output.stdout),
            String::from_utf8_lossy(&output.stderr)
        );
        return;
    }
    use std::os::unix::fs::{DirBuilderExt, PermissionsExt};
    let id = "0123456789abcdef";
    let dir = reagent::checkpoint::directory(id).unwrap();
    std::fs::DirBuilder::new()
        .recursive(true)
        .mode(0o700)
        .create(&dir)
        .unwrap();
    let path = dir.join("checkpoint.json");
    std::fs::write(&path, b"corrupt checkpoint").unwrap();
    std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o600)).unwrap();
    assert!(reagent::checkpoint::load(id).is_err());
    let error = reagent::session_api::resume_session(id).err().unwrap();
    assert_eq!(
        error.code, "unavailable",
        "failed load must not leave a live owner: {error:?}"
    );
}
