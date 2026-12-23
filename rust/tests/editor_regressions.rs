use std::fs::File;
use std::io::{Read, Write};
use std::os::fd::{AsRawFd, FromRawFd};
use std::os::unix::fs::PermissionsExt;
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

#[test]
fn failed_editor_keeps_written_draft_and_reports_its_path() {
    let root = tempfile::tempdir().unwrap();
    let editor = root.path().join("editor");
    let drafts = root.path().join("drafts");
    std::fs::create_dir(&drafts).unwrap();
    std::fs::write(
        &editor,
        "#!/bin/sh\nprintf 'valuable draft\\n' > \"$1\"\nexit 7\n",
    )
    .unwrap();
    std::fs::set_permissions(&editor, std::fs::Permissions::from_mode(0o700)).unwrap();
    let (mut master, mut slave) = (-1, -1);
    assert_eq!(
        unsafe {
            libc::openpty(
                &mut master,
                &mut slave,
                std::ptr::null_mut(),
                std::ptr::null_mut(),
                std::ptr::null_mut(),
            )
        },
        0
    );
    for fd in [master, slave] {
        assert_eq!(
            unsafe { libc::fcntl(fd, libc::F_SETFD, libc::FD_CLOEXEC) },
            0
        );
    }
    let mut master = unsafe { File::from_raw_fd(master) };
    let slave = unsafe { File::from_raw_fd(slave) };
    let mut child = Command::new(env!("CARGO_BIN_EXE_reagent"))
        .env_clear()
        .env("PATH", "/usr/bin:/bin")
        .env("HOME", root.path())
        .env("XDG_CACHE_HOME", root.path().join("cache"))
        .env("TMPDIR", &drafts)
        .env("TERM", "dumb")
        .env("NO_COLOR", "1")
        .env("VISUAL", &editor)
        .env("OPENAI_API_KEY", "offline-key")
        .env("REAGENT_OPENAI_BASE_URL", "http://127.0.0.1:9")
        .args(["chat", "--model", "gpt-6-luna", "--workspace"])
        .arg(root.path())
        .stdin(Stdio::from(slave.try_clone().unwrap()))
        .stderr(Stdio::from(slave))
        .stdout(Stdio::null())
        .spawn()
        .unwrap();
    fn prompt(master: &mut File, marker: &[u8]) -> String {
        let deadline = Instant::now() + Duration::from_secs(10);
        let mut output = Vec::new();
        while !(marker.is_empty()
            || output
                .windows(marker.len().max(1))
                .any(|window| window == marker))
            || !output.ends_with(b"> ")
        {
            let left = deadline.saturating_duration_since(Instant::now());
            assert!(
                !left.is_zero(),
                "timed out waiting for prompt: {}",
                String::from_utf8_lossy(&output)
            );
            let mut fd = libc::pollfd {
                fd: master.as_raw_fd(),
                events: libc::POLLIN,
                revents: 0,
            };
            assert!(
                unsafe { libc::poll(&mut fd, 1, left.as_millis().min(i32::MAX as u128) as i32) }
                    > 0
            );
            let mut buffer = [0; 4096];
            let n = master.read(&mut buffer).unwrap();
            assert!(n > 0);
            output.extend_from_slice(&buffer[..n]);
        }
        String::from_utf8_lossy(&output).into_owned()
    }
    prompt(&mut master, b"");
    master.write_all(b"/edit\r").unwrap();
    let output = prompt(&mut master, b"command exited with status 7");
    master.write_all(b"/exit\r").unwrap();
    assert!(child.wait().unwrap().success());
    assert!(output.contains("command exited with status 7"), "{output}");
    let paths: Vec<_> = std::fs::read_dir(&drafts)
        .unwrap()
        .map(|e| e.unwrap().path())
        .collect();
    assert_eq!(
        paths.len(),
        1,
        "draft must remain after editor failure: {output}"
    );
    assert_eq!(std::fs::read(&paths[0]).unwrap(), b"valuable draft\n");
    assert_eq!(
        std::fs::metadata(&paths[0]).unwrap().permissions().mode() & 0o777,
        0o600
    );
    assert!(
        output.contains(paths[0].to_str().unwrap()),
        "recovery path not reported: {output}"
    );
}
