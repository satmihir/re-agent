use std::fs::File;
use std::io::{Read, Write};
use std::os::fd::{AsRawFd, FromRawFd};
use std::process::{Child, Command, Stdio};
use std::time::{Duration, Instant};

fn chat(workspace: &std::path::Path, cache: &std::path::Path) -> (Child, File) {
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
    let master = unsafe { File::from_raw_fd(master) };
    let slave = unsafe { File::from_raw_fd(slave) };
    let child = Command::new(env!("CARGO_BIN_EXE_reagent"))
        .env_clear()
        .env("PATH", "/usr/bin:/bin")
        .env("HOME", cache)
        .env("XDG_CACHE_HOME", cache)
        .env("TERM", "dumb")
        .env("NO_COLOR", "1")
        .env("OPENAI_API_KEY", "offline-test-key")
        .env("REAGENT_OPENAI_BASE_URL", "http://127.0.0.1:9")
        .args(["chat", "--model", "gpt-6-luna", "--workspace"])
        .arg(workspace)
        .stdin(Stdio::from(slave.try_clone().unwrap()))
        .stdout(Stdio::null())
        .stderr(Stdio::from(slave))
        .spawn()
        .unwrap();
    (child, master)
}

fn wait_for_prompt(master: &mut File, marker: &[u8]) {
    let until = Instant::now() + Duration::from_secs(10);
    let mut data = Vec::new();
    while !(marker.is_empty()
        || data
            .windows(marker.len().max(1))
            .any(|window| window == marker))
        || !data.ends_with(b"> ")
    {
        let remaining = until.saturating_duration_since(Instant::now());
        assert!(
            !remaining.is_zero(),
            "prompt not received: {}",
            String::from_utf8_lossy(&data)
        );
        let mut fd = libc::pollfd {
            fd: master.as_raw_fd(),
            events: libc::POLLIN,
            revents: 0,
        };
        assert!(
            unsafe {
                libc::poll(
                    &mut fd,
                    1,
                    remaining.as_millis().min(i32::MAX as u128) as i32,
                )
            } > 0,
            "prompt not received"
        );
        let mut buffer = [0; 8192];
        let count = master.read(&mut buffer).unwrap();
        assert!(count > 0);
        data.extend_from_slice(&buffer[..count]);
    }
}

#[test]
fn repeated_input_after_another_chat_is_saved_again() {
    let dir = tempfile::tempdir().unwrap();
    let workspace = dir.path().join("workspace");
    let cache = dir.path().join("cache");
    std::fs::create_dir(&workspace).unwrap();
    let (mut first, mut a) = chat(&workspace, &cache);
    wait_for_prompt(&mut a, b"");
    let (mut second, mut b) = chat(&workspace, &cache);
    wait_for_prompt(&mut b, b"");
    let history_dir = if cfg!(target_os = "macos") {
        cache.join("Library/Caches")
    } else {
        cache.clone()
    }
    .join("reagent/input-history");
    for (index, command, marker) in [
        (0, "/status", "tool calls per turn"),
        (1, "/help", "Pasted text is sent as one message"),
        (0, "/status", "tool calls per turn"),
    ] {
        let terminal = if index == 0 { &mut a } else { &mut b };
        write!(terminal, "{command}\r").unwrap();
        wait_for_prompt(terminal, marker.as_bytes());
    }
    let path = std::fs::read_dir(history_dir)
        .unwrap()
        .map(|entry| entry.unwrap().path())
        .find(|path| path.extension().is_some_and(|ext| ext == "json"))
        .unwrap();
    let history: Vec<String> = serde_json::from_slice(&std::fs::read(path).unwrap()).unwrap();
    for (child, terminal) in [(&mut first, &mut a), (&mut second, &mut b)] {
        terminal.write_all(b"/exit\r").unwrap();
        assert!(child.wait().unwrap().success());
    }
    assert_eq!(history, ["/status", "/help", "/status"]);
}
