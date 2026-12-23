use serde_json::{json, Value};
use std::fs::{self, File};
use std::io::{Read, Write};
use std::os::fd::{AsRawFd, FromRawFd};
use std::os::unix::process::CommandExt;
use std::process::{Child, Command, Stdio};
use std::time::{Duration, Instant};

struct Terminal {
    master: Option<File>,
    child: Child,
    output: Vec<u8>,
    seen: usize,
}

impl Terminal {
    fn start(command: &mut Command) -> Self {
        let (mut master, mut slave) = (-1, -1);
        let mut size = libc::winsize {
            ws_row: 24,
            ws_col: 80,
            ws_xpixel: 0,
            ws_ypixel: 0,
        };
        assert_eq!(
            unsafe {
                libc::openpty(
                    &mut master,
                    &mut slave,
                    std::ptr::null_mut(),
                    std::ptr::null_mut(),
                    &mut size,
                )
            },
            0
        );
        let master = unsafe { File::from_raw_fd(master) };
        let slave = unsafe { File::from_raw_fd(slave) };
        for fd in [master.as_raw_fd(), slave.as_raw_fd()] {
            assert_eq!(
                unsafe { libc::fcntl(fd, libc::F_SETFD, libc::FD_CLOEXEC) },
                0
            );
        }
        let flags = unsafe { libc::fcntl(master.as_raw_fd(), libc::F_GETFL) };
        assert!(flags >= 0);
        assert_eq!(
            unsafe { libc::fcntl(master.as_raw_fd(), libc::F_SETFL, flags | libc::O_NONBLOCK) },
            0
        );
        command
            .stdin(slave.try_clone().unwrap())
            .stdout(slave.try_clone().unwrap())
            .stderr(slave);
        unsafe {
            command.pre_exec(|| {
                if libc::setsid() < 0 || libc::ioctl(0, libc::TIOCSCTTY as _, 0) < 0 {
                    return Err(std::io::Error::last_os_error());
                }
                Ok(())
            });
        }
        let child = command.spawn().unwrap();
        command
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null());
        Self {
            master: Some(master),
            child,
            output: Vec::new(),
            seen: 0,
        }
    }

    fn send(&mut self, input: &[u8]) {
        self.seen = self.output.len();
        self.master.as_mut().unwrap().write_all(input).unwrap();
    }

    fn wait(&mut self, expected: &str) {
        let deadline = Instant::now() + Duration::from_secs(10);
        loop {
            if let Some(offset) = self.output[self.seen..]
                .windows(expected.len())
                .position(|x| x == expected.as_bytes())
            {
                self.seen += offset + expected.len();
                return;
            }
            assert!(
                Instant::now() < deadline,
                "missing {expected:?} in {}",
                String::from_utf8_lossy(&self.output)
            );
            let mut buffer = [0; 8192];
            match self.master.as_mut().unwrap().read(&mut buffer) {
                Ok(n) => self.output.extend_from_slice(&buffer[..n]),
                Err(e)
                    if e.kind() == std::io::ErrorKind::WouldBlock
                        || e.kind() == std::io::ErrorKind::Interrupted
                        || e.raw_os_error() == Some(libc::EIO) => {}
                Err(e) => panic!("PTY read: {e}"),
            }
            std::thread::sleep(Duration::from_millis(10));
        }
    }
}

impl Drop for Terminal {
    fn drop(&mut self) {
        let _ = self.child.kill();
        drop(self.master.take());
        let _ = self.child.wait();
    }
}

#[test]
fn multiline_no_argument_commands_do_not_consume_pasted_paths() {
    let home = tempfile::tempdir().unwrap();
    let workspace = tempfile::tempdir().unwrap();
    let script = home.path().join("script.json");
    fs::write(
        &script,
        serde_json::to_vec(&json!([
            {"blocks":[{"kind":"text","text":"first-response-marker"}]},
            {"blocks":[{"kind":"text","text":"second-response-marker"}]},
            {"blocks":[{"kind":"text","text":"third-response-marker"}]}
        ]))
        .unwrap(),
    )
    .unwrap();
    let trace = home.path().join("traces");
    let mut command = Command::new(env!("CARGO_BIN_EXE_reagent"));
    command
        .env_clear()
        .env("PATH", "/usr/bin:/bin")
        .env("TERM", "dumb")
        .env("HOME", home.path())
        .env("XDG_CACHE_HOME", home.path().join("cache"))
        .args(["chat", "--workspace"])
        .arg(workspace.path())
        .arg("--scripted")
        .arg(script)
        .arg("--trace-dir")
        .arg(&trace);
    let mut tty = Terminal::start(&mut command);
    tty.wait("> ");
    tty.send(b"remember previous work\r");
    tty.wait("first-response-marker");
    tty.wait("> ");
    let reset = "/reset documentation\nPlease inspect src/naïve file.txt";
    tty.send(format!("\x1b[200~{reset}\x1b[201~\r").as_bytes());
    tty.wait("second-response-marker");
    tty.wait("> ");
    let exit = "/exit notes\nPlease inspect src/naïve file.txt";
    tty.send(format!("\x1b[200~{exit}\x1b[201~\r").as_bytes());
    tty.wait("third-response-marker");
    tty.wait("> ");
    tty.send(b"/reset extra\r");
    tty.wait("usage: /reset");
    tty.wait("> ");
    tty.send(b"/exit\r");
    let deadline = Instant::now() + Duration::from_secs(10);
    while tty.child.try_wait().unwrap().is_none() {
        assert!(Instant::now() < deadline, "chat did not exit");
        std::thread::sleep(Duration::from_millis(10));
    }
    let events: Vec<Value> = fs::read_dir(trace)
        .unwrap()
        .flat_map(|entry| {
            let text = fs::read_to_string(entry.unwrap().path().join("events.jsonl")).unwrap();
            text.lines()
                .map(|line| serde_json::from_str(line).unwrap())
                .collect::<Vec<Value>>()
        })
        .collect();
    let last = events
        .iter()
        .filter(|event| event["type"] == "model.requested")
        .max_by_key(|event| event["data"]["history"].as_array().unwrap().len())
        .unwrap();
    let users: Vec<_> = last["data"]["history"]
        .as_array()
        .unwrap()
        .iter()
        .filter_map(|entry| entry["user"]["text"].as_str())
        .collect();
    assert_eq!(users, ["remember previous work", reset, exit]);
}
