use reagent::tools::{execute, ToolState};
use serde_json::json;

#[test]
fn file_creation_respects_umask_and_overwrite_preserves_mode() {
    use std::os::unix::fs::PermissionsExt;
    if let Ok(mask) = std::env::var("REAGENT_TEST_FILE_UMASK") {
        let mask = u32::from_str_radix(&mask, 8).unwrap();
        unsafe {
            libc::umask(mask as libc::mode_t);
        }
        let root = tempfile::tempdir().unwrap();
        let config = json!({"workspace": root.path()});
        let mut state = ToolState::new(&config).unwrap();
        let result = execute(
            &mut state,
            &config,
            "write_file",
            &json!({"path":"created", "content":"secret"}).to_string(),
        )
        .unwrap();
        assert_eq!(result["ok"], true, "{result}");
        let path = root.path().join("created");
        assert_eq!(
            std::fs::metadata(&path).unwrap().permissions().mode() & 0o777,
            0o644 & !mask
        );
        std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o751)).unwrap();
        let result = execute(
            &mut state,
            &config,
            "write_file",
            &json!({"path":"created", "content":"replacement"}).to_string(),
        )
        .unwrap();
        assert_eq!(result["ok"], true, "{result}");
        assert_eq!(
            std::fs::metadata(&path).unwrap().permissions().mode() & 0o777,
            0o751
        );
        assert_eq!(std::fs::read_to_string(path).unwrap(), "replacement");
        return;
    }
    for mask in ["077", "027", "000"] {
        let output = std::process::Command::new(std::env::current_exe().unwrap())
            .args([
                "--exact",
                "file_creation_respects_umask_and_overwrite_preserves_mode",
                "--nocapture",
            ])
            .env("REAGENT_TEST_FILE_UMASK", mask)
            .output()
            .unwrap();
        assert!(
            output.status.success(),
            "subprocess failed with umask {mask}:\nstdout:\n{}\nstderr:\n{}",
            String::from_utf8_lossy(&output.stdout),
            String::from_utf8_lossy(&output.stderr)
        );
    }
}
