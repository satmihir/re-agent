use serde_json::{json, Value};
use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};
use std::process::{Child, Command, Stdio};
use std::time::{Duration, Instant};

fn command(directory: &tempfile::TempDir, mode: &str) -> Command {
    let mut command = Command::new(env!("CARGO_BIN_EXE_reagent"));
    command
        .env_clear()
        .env("PATH", "/usr/bin:/bin")
        .env("HOME", directory.path())
        .env("XDG_CACHE_HOME", directory.path().join("cache"))
        .env("NO_COLOR", "1")
        .env("REAGENT_RESPONSE_HEADER_TIMEOUT", "10")
        .env("REAGENT_RESPONSE_IDLE_TIMEOUT", "10")
        .args([mode, "--workspace"])
        .arg(directory.path());
    command
}

fn request(listener: &TcpListener, child: &mut Child) -> (TcpStream, Value) {
    let deadline = Instant::now() + Duration::from_secs(5);
    let mut stream = loop {
        if let Ok((stream, _)) = listener.accept() {
            break stream;
        }
        if Instant::now() >= deadline || child.try_wait().unwrap().is_some() {
            let _ = child.kill();
            let _ = child.wait();
            panic!("binary exited or failed to reach the local HTTP request boundary");
        }
        std::thread::sleep(Duration::from_millis(10));
    };
    stream.set_nonblocking(false).unwrap();
    stream
        .set_read_timeout(Some(Duration::from_secs(2)))
        .unwrap();
    let mut bytes = Vec::new();
    loop {
        let mut byte = [0];
        stream.read_exact(&mut byte).unwrap();
        bytes.push(byte[0]);
        if bytes.ends_with(b"\r\n\r\n") {
            break;
        }
    }
    let headers = String::from_utf8(bytes).unwrap();
    let size = headers
        .lines()
        .find_map(|line| {
            let (key, value) = line.split_once(':')?;
            key.eq_ignore_ascii_case("content-length")
                .then(|| value.trim().parse::<usize>().unwrap())
        })
        .unwrap();
    let mut body = vec![0; size];
    stream.read_exact(&mut body).unwrap();
    (stream, serde_json::from_slice(&body).unwrap())
}

fn respond(stream: &mut TcpStream, streaming: bool) {
    respond_with(stream, streaming, "second turn works", 13);
}
fn respond_with(stream: &mut TcpStream, streaming: bool, text: &str, input_tokens: i64) {
    let response = serde_json::to_vec(&json!({
        "id":"local-response","status":"completed","model":"gpt-6-luna",
        "output":[{"type":"message","id":"local-message","role":"assistant","content":[{"type":"output_text","text":text}]}],
        "usage":{"input_tokens":input_tokens,"input_tokens_details":{"cached_tokens":0},"output_tokens":3}
    })).unwrap();
    let (body, content_type) = if streaming {
        let response: Value = serde_json::from_slice(&response).unwrap();
        (
            format!(
                "event: response.completed\ndata: {}\n\n",
                json!({"type":"response.completed","response":response})
            )
            .into_bytes(),
            "text/event-stream",
        )
    } else {
        (response, "application/json")
    };
    write!(stream, "HTTP/1.1 200 OK\r\nContent-Type: {content_type}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n", body.len()).unwrap();
    stream.write_all(&body).unwrap();
}

#[test]
fn sigint_cancels_stalled_run_and_chat_accepts_the_next_turn() {
    for mode in ["run", "chat"] {
        let directory = tempfile::tempdir().unwrap();
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        listener.set_nonblocking(true).unwrap();
        let mut command = command(&directory, mode);
        command.env("OPENAI_API_KEY", "offline-key").env(
            "REAGENT_OPENAI_BASE_URL",
            format!("http://{}", listener.local_addr().unwrap()),
        );
        if mode == "run" {
            command.arg("first stalled turn");
        }
        let mut child = command
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .unwrap();
        child
            .stdin
            .take()
            .unwrap()
            .write_all(if mode == "chat" {
                b"first stalled turn\nsecond ordinary turn\n/exit\n"
            } else {
                b""
            })
            .unwrap();
        let (mut stalled, first) = request(&listener, &mut child);
        assert!(first.to_string().contains("first stalled turn"));
        assert_eq!(
            unsafe { libc::kill(child.id() as libc::pid_t, libc::SIGINT) },
            0
        );
        if mode == "chat" {
            let (mut followup, second) = request(&listener, &mut child);
            assert!(second.to_string().contains("second ordinary turn"));
            respond(&mut followup, second["stream"].as_bool().unwrap_or(false));
        } else {
            stalled
                .set_read_timeout(Some(Duration::from_secs(3)))
                .unwrap();
            let mut byte = [0];
            assert_eq!(
                stalled.read(&mut byte).unwrap(),
                0,
                "cancelled request connection must close before the ten-second HTTP timeout"
            );
        }
        let output = child.wait_with_output().unwrap();
        let stderr = String::from_utf8(output.stderr).unwrap();
        assert_eq!(
            output.status.code(),
            Some(if mode == "chat" { 0 } else { 1 }),
            "{mode}: {stderr}"
        );
        assert!(stderr.contains("– cancelled · 1 step"), "{mode}: {stderr}");
        assert!(!stderr.contains("provider_error"), "{mode}: {stderr}");
        assert_eq!(
            output.stdout,
            if mode == "chat" {
                b"second turn works\n".as_slice()
            } else {
                b""
            }
        );
        if mode == "chat" {
            assert!(stderr.contains("0 tool calls"), "{stderr}");
        }
    }
}

#[test]
fn proxy_header_masks_fixture_password_without_hiding_the_endpoint() {
    let directory = tempfile::tempdir().unwrap();
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    listener.set_nonblocking(true).unwrap();
    let authority = listener.local_addr().unwrap();
    let mut command = command(&directory, "run");
    command
        .env("API_PROXY_PROVIDER", "openai")
        .env(
            "API_PROXY_URL",
            format!("http://fixture:fixture-password@{authority}/proxy-responses"),
        )
        .arg("ordinary request");
    let mut child = command
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    let (mut stream, request) = request(&listener, &mut child);
    respond(&mut stream, request["stream"].as_bool().unwrap_or(false));
    let output = child.wait_with_output().unwrap();
    let stderr = String::from_utf8(output.stderr).unwrap();
    assert!(output.status.success(), "{stderr}");
    assert!(
        stderr.contains(&format!(
            "requests go to http://fixture:xxxxx@{authority}/proxy-responses (API_PROXY_URL)\n"
        )),
        "{stderr}"
    );
    assert!(!stderr.contains("fixture-password"), "{stderr}");
    assert_eq!(output.stdout, b"second turn works\n");
}

struct Pty {
    terminal: Option<std::fs::File>,
    child: Child,
    raw: Vec<u8>,
    observed: usize,
}

impl Pty {
    fn start(command: &mut Command) -> Self {
        Self::start_output(command, true)
    }

    fn start_output(command: &mut Command, stdout_tty: bool) -> Self {
        use std::os::{
            fd::{AsRawFd, FromRawFd},
            unix::process::CommandExt,
        };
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
        let terminal = unsafe { std::fs::File::from_raw_fd(master) };
        let slave = unsafe { std::fs::File::from_raw_fd(slave) };
        // openpty does not promise close-on-exec; parallel children must not retain other PTYs.
        for fd in [terminal.as_raw_fd(), slave.as_raw_fd()] {
            assert_eq!(
                unsafe { libc::fcntl(fd, libc::F_SETFD, libc::FD_CLOEXEC) },
                0
            );
        }
        let flags = unsafe { libc::fcntl(master, libc::F_GETFL) };
        assert!(flags >= 0);
        assert_eq!(
            unsafe { libc::fcntl(master, libc::F_SETFL, flags | libc::O_NONBLOCK) },
            0
        );
        command.stdin(slave.try_clone().unwrap());
        if stdout_tty {
            command.stdout(slave.try_clone().unwrap());
        } else {
            command.stdout(Stdio::piped());
        }
        command.stderr(slave);
        unsafe {
            command.pre_exec(|| {
                if libc::setsid() < 0 || libc::ioctl(0, libc::TIOCSCTTY as _, 0) < 0 {
                    return Err(std::io::Error::last_os_error());
                }
                Ok(())
            });
        }
        let child = command.spawn().unwrap();
        // Command retains its configured stdio after spawning, including the slave handles.
        command
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null());
        Self {
            terminal: Some(terminal),
            child,
            raw: Vec::new(),
            observed: 0,
        }
    }

    fn wait(&mut self, marker: &[u8]) {
        let deadline = Instant::now() + Duration::from_secs(5);
        loop {
            if let Some(offset) = self.raw[self.observed..]
                .windows(marker.len())
                .position(|window| window == marker)
            {
                self.observed += offset + marker.len();
                return;
            }
            assert!(
                Instant::now() < deadline,
                "missing {:?} in {}",
                String::from_utf8_lossy(marker),
                String::from_utf8_lossy(&self.raw)
            );
            self.pump();
        }
    }

    fn drain(&mut self) -> std::io::Result<()> {
        let mut bytes = [0; 8192];
        match self.terminal.as_mut().unwrap().read(&mut bytes) {
            Ok(count) => self.raw.extend_from_slice(&bytes[..count]),
            Err(error)
                if matches!(
                    error.kind(),
                    std::io::ErrorKind::WouldBlock | std::io::ErrorKind::Interrupted
                ) || error.raw_os_error() == Some(libc::EIO) => {}
            Err(error) => return Err(error),
        }
        Ok(())
    }

    fn pump(&mut self) {
        self.drain().unwrap();
        std::thread::sleep(Duration::from_millis(10));
    }

    fn request(&mut self, listener: &TcpListener) -> (TcpStream, Value) {
        use std::os::fd::AsRawFd;
        let deadline = Instant::now() + Duration::from_secs(5);
        loop {
            let mut poll = libc::pollfd {
                fd: listener.as_raw_fd(),
                events: libc::POLLIN,
                revents: 0,
            };
            if unsafe { libc::poll(&mut poll, 1, 0) } > 0 {
                let result = request(listener, &mut self.child);
                self.drain().unwrap();
                self.observed = self.raw.len();
                return result;
            }
            assert!(
                Instant::now() < deadline,
                "HTTP request missing; terminal: {}",
                String::from_utf8_lossy(&self.raw)
            );
            self.pump();
        }
    }

    fn send(&mut self, bytes: &[u8]) {
        self.observed = self.raw.len();
        self.terminal.as_mut().unwrap().write_all(bytes).unwrap();
    }
}

impl Drop for Pty {
    fn drop(&mut self) {
        let _ = self.child.kill();
        // Closing the master releases Darwin's pending slave output before reaping.
        drop(self.terminal.take());
        let _ = self.child.wait();
    }
}

#[test]
fn pty_fixture_idle_reads_and_cleanup_with_pending_output_are_bounded() {
    let mut command = Command::new("/bin/sh");
    command.args([
        "-c",
        "printf 'fixture ready\\n'; while :; do printf 'pending output\\n'; done",
    ]);
    let mut pty = Pty::start(&mut command);
    pty.wait(b"fixture ready");
    std::thread::sleep(Duration::from_millis(50));
    let start = Instant::now();
    drop(pty);
    assert!(start.elapsed() < Duration::from_secs(2));

    let mut command = Command::new("/bin/sh");
    command.args(["-c", "printf 'fixture idle\\n'; exec sleep 30"]);
    let mut pty = Pty::start(&mut command);
    pty.wait(b"fixture idle");
    let start = Instant::now();
    pty.pump();
    assert!(start.elapsed() < Duration::from_secs(1));
}

fn assert_cancelled_trace_restore(output: &str) {
    let trace = output.find("trace: ").unwrap();
    let (before, cursor) = output[..trace].rsplit_once("\x1b[?2026h").unwrap();
    assert!(
        cursor.starts_with("\x1b[") && cursor.ends_with(";1H"),
        "cancellation trace lacks its insertion cursor: {output}"
    );
    assert!(
        before.rfind("\x1b[?2026l") > before.rfind("\x1b[?2026h"),
        "cancellation trace starts inside an unpublished update: {output}"
    );
    let caret = before
        .rsplit("\x1b[")
        .find_map(|sequence| {
            let (coordinates, _) = sequence.split_once('H')?;
            coordinates
                .chars()
                .all(|ch| ch.is_ascii_digit() || ch == ';')
                .then(|| format!("\x1b[{coordinates}H"))
        })
        .unwrap();
    let end = trace + output[trace..].find('\x1b').unwrap();
    let restore = output[end..]
        .strip_prefix("\x1b[r")
        .unwrap_or(&output[end..]);
    assert!(
        restore.starts_with(&format!("{caret}\x1b[?2026l")),
        "cancellation trace lacks its exact synchronized caret restore: {output}"
    );
}

#[test]
fn pty_turn_reader_preserves_draft_resize_and_one_queued_submission() {
    use std::os::fd::AsRawFd;
    let directory = tempfile::tempdir().unwrap();
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    listener.set_nonblocking(true).unwrap();
    let mut command = command(&directory, "chat");
    command.env("OPENAI_API_KEY", "offline-key").env(
        "REAGENT_OPENAI_BASE_URL",
        format!("http://{}", listener.local_addr().unwrap()),
    );
    let mut pty = Pty::start(&mut command);
    pty.wait("❯ ".as_bytes());
    pty.send(b"first held turn\r");
    let (mut first, _) = pty.request(&listener);
    pty.send(b"second queued");
    pty.wait("❯ second queued".as_bytes());
    let size = libc::winsize {
        ws_row: 24,
        ws_col: 60,
        ws_xpixel: 0,
        ws_ypixel: 0,
    };
    assert_eq!(
        unsafe {
            libc::ioctl(
                pty.terminal.as_ref().unwrap().as_raw_fd(),
                libc::TIOCSWINSZ,
                &size,
            )
        },
        0
    );
    pty.wait("─".repeat(60).as_bytes());
    pty.send(b"\r");
    pty.wait(b"  queued");
    assert_eq!(
        listener.accept().unwrap_err().kind(),
        std::io::ErrorKind::WouldBlock
    );
    respond(&mut first, false);
    let (mut second, body) = pty.request(&listener);
    assert!(body.to_string().contains("second queued"));
    respond(&mut second, false);
    pty.wait(b"\x1b[?2004h");
    pty.send(b"/exit\r");
}

#[test]
fn pty_turn_cancellation_discards_queued_text_before_next_request() {
    let directory = tempfile::tempdir().unwrap();
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    listener.set_nonblocking(true).unwrap();
    let mut command = command(&directory, "chat");
    command.env_remove("NO_COLOR").env("TERM", "xterm-256color");
    command.env("OPENAI_API_KEY", "offline-key").env(
        "REAGENT_OPENAI_BASE_URL",
        format!("http://{}", listener.local_addr().unwrap()),
    );
    let mut pty = Pty::start(&mut command);
    pty.wait("❯ ".as_bytes());
    pty.send(b"first held turn\r");
    let (_first, _) = pty.request(&listener);
    pty.send(b"stale queued input\r");
    pty.wait(b"  queued");
    pty.send(b"\x03");
    pty.wait(b"\x1b[?2004h");
    let output = String::from_utf8_lossy(&pty.raw);
    assert!(output.contains("cancelled"));
    assert_cancelled_trace_restore(&output);
    assert!(
        output.contains("\x1b[2m  interrupted; inspect unknown effects before continuing\x1b[0m"),
        "{output}"
    );
    let trace = output.find("trace: ").unwrap();
    let prompt = output[..trace].rfind("❯ ").unwrap();
    assert!(
        output[prompt..trace].starts_with("❯ stale queued input\r\n"),
        "{output}"
    );
    assert_eq!(
        listener.accept().unwrap_err().kind(),
        std::io::ErrorKind::WouldBlock
    );
    pty.send(b"fresh ordinary turn\r");
    let (mut second, body) = pty.request(&listener);
    assert!(body.to_string().contains("fresh ordinary turn"));
    assert!(!body.to_string().contains("stale queued input"));
    respond(&mut second, false);
    pty.wait(b"\x1b[?2004h");
    pty.send(b"/exit\r");
}

#[test]
fn pty_unsubmitted_draft_survives_completion_and_is_edited_before_submit() {
    let directory = tempfile::tempdir().unwrap();
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    listener.set_nonblocking(true).unwrap();
    let mut command = command(&directory, "chat");
    command.env("OPENAI_API_KEY", "offline-key").env(
        "REAGENT_OPENAI_BASE_URL",
        format!("http://{}", listener.local_addr().unwrap()),
    );
    let mut pty = Pty::start(&mut command);
    pty.wait("❯ ".as_bytes());
    pty.send(b"first held turn\r");
    let (mut first, _) = pty.request(&listener);
    pty.send(b"follow-up");
    pty.wait("❯ follow-up".as_bytes());
    respond(&mut first, false);
    pty.wait(b"\x1b[?2004h");
    assert_eq!(
        listener.accept().unwrap_err().kind(),
        std::io::ErrorKind::WouldBlock
    );
    pty.send(b"\x01edited \x05\r");
    let (mut second, body) = pty.request(&listener);
    assert!(body.to_string().contains("edited follow-up"));
    respond(&mut second, false);
    pty.wait(b"\x1b[?2004h");
    pty.send(b"/exit\r");
}

#[test]
fn fresh_model_announces_session_before_switch_and_accepts_the_next_turn() {
    let directory = tempfile::tempdir().unwrap();
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    listener.set_nonblocking(true).unwrap();
    let mut command = command(&directory, "chat");
    command.env("OPENAI_API_KEY", "offline-key").env(
        "REAGENT_OPENAI_BASE_URL",
        format!("http://{}", listener.local_addr().unwrap()),
    );
    let mut child = command
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    child
        .stdin
        .take()
        .unwrap()
        .write_all(b"first\n/model gpt-6-luna fresh\nnext\n/exit\n")
        .unwrap();
    let (mut first, _) = request(&listener, &mut child);
    respond(&mut first, false);
    let (mut second, body) = request(&listener, &mut child);
    assert_eq!(body["model"], "gpt-6-luna");
    respond(&mut second, false);
    let output = child.wait_with_output().unwrap();
    let stderr = String::from_utf8(output.stderr).unwrap();
    assert!(output.status.success(), "{stderr}");
    let switch = stderr.find("switched to gpt-6-luna").unwrap();
    let announcement = stderr.rfind(" · resume: reagent chat --resume ").unwrap();
    assert!(announcement < switch, "{stderr}");
    let summaries = stderr.lines().filter(|line| line.starts_with("✓ ")).count();
    assert_eq!(summaries, 2, "{stderr}");
    assert!(stderr[..announcement].contains("0 tool calls"), "{stderr}");
}

#[test]
fn checkpoint_publication_failure_stops_chat_before_reply_recap_or_next_request() {
    let directory = tempfile::tempdir().unwrap();
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    listener.set_nonblocking(true).unwrap();
    let mut command = command(&directory, "chat");
    command.env("OPENAI_API_KEY", "offline-key").env(
        "REAGENT_OPENAI_BASE_URL",
        format!("http://{}", listener.local_addr().unwrap()),
    );
    let mut child = command
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    child
        .stdin
        .take()
        .unwrap()
        .write_all(b"first\nsecond must not run\n/exit\n")
        .unwrap();
    let (mut first, _) = request(&listener, &mut child);
    let sessions = directory.path().join(if cfg!(target_os = "macos") {
        "Library/Caches/reagent/sessions"
    } else {
        "cache/reagent/sessions"
    });
    let session = std::fs::read_dir(sessions)
        .unwrap()
        .next()
        .unwrap()
        .unwrap()
        .path();
    let checkpoint = session.join("checkpoint.json");
    std::fs::remove_file(&checkpoint).unwrap();
    std::fs::create_dir(&checkpoint).unwrap();
    respond(&mut first, false);
    let output = child.wait_with_output().unwrap();
    let stderr = String::from_utf8(output.stderr).unwrap();
    assert_eq!(output.status.code(), Some(1), "{stderr}");
    assert!(
        stderr.contains("error: session checkpoint failed: save session "),
        "{stderr}"
    );
    assert!(
        stderr.ends_with("replace checkpoint: path already exists; stop using this chat\n"),
        "{stderr}"
    );
    assert!(!stderr.contains("persistence_error ·"), "{stderr}");
    assert!(!stderr.contains("✓ "), "{stderr}");
    assert!(output.stdout.is_empty());
    assert_eq!(
        listener.accept().unwrap_err().kind(),
        std::io::ErrorKind::WouldBlock
    );
}

#[test]
fn chat_compacts_before_the_next_turn_at_eighty_percent() {
    let directory = tempfile::tempdir().unwrap();
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    listener.set_nonblocking(true).unwrap();
    let mut child = command(&directory, "chat")
        .env("OPENAI_API_KEY", "offline-key")
        .env(
            "REAGENT_OPENAI_BASE_URL",
            format!("http://{}", listener.local_addr().unwrap()),
        )
        .env("REAGENT_CONTEXT_WINDOW_TOKENS", "100000")
        .arg("--trace-dir")
        .arg(directory.path().join("automatic-audit"))
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    child
        .stdin
        .as_mut()
        .unwrap()
        .write_all(b"first task\nsecond task\n/exit\n")
        .unwrap();
    let (mut stream, body) = request(&listener, &mut child);
    respond_with(
        &mut stream,
        body["stream"].as_bool().unwrap_or(false),
        "first reply",
        80000,
    );
    let (mut stream, body) = request(&listener, &mut child);
    assert!(
        body.to_string().contains("Write a handoff summary"),
        "{body}"
    );
    assert!(!body.to_string().contains("second task"), "{body}");
    respond_with(
        &mut stream,
        body["stream"].as_bool().unwrap_or(false),
        "retained summary",
        13,
    );
    let (mut stream, body) = request(&listener, &mut child);
    assert!(body.to_string().contains("retained summary"), "{body}");
    assert!(body.to_string().contains("second task"), "{body}");
    respond(&mut stream, body["stream"].as_bool().unwrap_or(false));
    drop(child.stdin.take());
    let output = child.wait_with_output().unwrap();
    let stderr = String::from_utf8(output.stderr).unwrap();
    assert!(output.status.success(), "{stderr}");
    assert!(
        stderr.contains("context 80% of the window; compacting before this turn\n"),
        "{stderr}"
    );
    assert!(stderr.contains("compacted: "), "{stderr}");
    assert_eq!(output.stdout, b"first reply\nsecond turn works\n");
    let audit = cli_trace_records(&directory.path().join("automatic-audit"));
    let finished = audit
        .iter()
        .find(|record| record["type"] == "compaction.finished")
        .unwrap();
    assert_eq!(finished["data"]["summary"], "retained summary");
    assert_eq!(finished["data"]["usage"]["input_tokens"], 13);
    assert_eq!(finished["data"]["automatic"], true);
    let operation = &finished["run_id"];
    assert!(audit
        .iter()
        .any(|record| record["run_id"] == *operation && record["type"] == "api.attempt.started"));
    assert!(audit
        .iter()
        .any(|record| record["run_id"] == *operation && record["type"] == "api.attempt.finished"));
}

#[test]
fn pty_workspace_consent_discards_typeahead_and_requires_fresh_non_numeric_keys() {
    for (keys, allowed) in [
        (b"\r".as_slice(), false),
        (b"1\r".as_slice(), false),
        (b"\x1b[A\r".as_slice(), true),
    ] {
        let directory = tempfile::tempdir().unwrap();
        let destination = tempfile::tempdir().unwrap();
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        listener.set_nonblocking(true).unwrap();
        let mut command = command(&directory, "chat");
        command
            .env("OPENAI_API_KEY", "offline-key")
            .env(
                "REAGENT_OPENAI_BASE_URL",
                format!("http://{}", listener.local_addr().unwrap()),
            )
            .arg("--read-only");
        let mut pty = Pty::start(&mut command);
        pty.wait("❯ ".as_bytes());
        pty.send(b"open another workspace\r");
        let (mut stream, _) = pty.request(&listener);
        pty.send(b"must discard typeahead\r");
        pty.wait(b"  queued");
        let arguments = json!({"path":destination.path()}).to_string();
        let response = json!({"id":"consent-fixture","object":"response","status":"completed","model":"gpt-6-luna","output":[{"type":"function_call","id":"item-consent","call_id":"call-consent","name":"request_workspace_access","arguments":arguments}],"usage":{"input_tokens":13,"output_tokens":3}}).to_string();
        write!(stream, "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{response}", response.len()).unwrap();
        stream.flush().unwrap();
        pty.wait(b"Workspace consent");
        let screen = String::from_utf8_lossy(&pty.raw);
        assert!(screen.contains("Authority: read only"), "{screen}");
        assert!(
            screen.contains(
                "Duration: until this chat exits, including /reset, /model, and compaction."
            ),
            "{screen}"
        );
        assert!(
            screen.contains("Files read here may be sent to the provider and recorded in traces."),
            "{screen}"
        );
        assert!(screen.contains("Location: \""), "{screen}");
        pty.wait(b"\x1b[?2026l");
        pty.wait(b"\x1b[?2026l");
        assert!(listener.accept().is_err(), "typeahead answered consent");
        pty.send(keys);
        let (mut stream, body) = pty.request(&listener);
        let request_text = body.to_string();
        assert!(!request_text.contains("must discard typeahead"), "{body}");
        assert_eq!(
            request_text.contains("permission_denied"),
            !allowed,
            "{body}"
        );
        respond(&mut stream, false);
        pty.wait(b"\x1b[?2004h");
        pty.send(b"fresh followup\r");
        let (mut stream, body) = pty.request(&listener);
        assert!(body.to_string().contains("fresh followup"), "{body}");
        respond(&mut stream, false);
        pty.wait(b"\x1b[?2004h");
        pty.send(b"/exit\r");
    }
}

#[test]
fn pty_model_picker_keeps_the_region_and_accepts_the_next_turn() {
    let directory = tempfile::tempdir().unwrap();
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    listener.set_nonblocking(true).unwrap();
    let mut command = command(&directory, "chat");
    command.env("OPENAI_API_KEY", "offline-key").env(
        "REAGENT_OPENAI_BASE_URL",
        format!("http://{}", listener.local_addr().unwrap()),
    );
    let mut pty = Pty::start(&mut command);
    pty.wait("❯ ".as_bytes());
    pty.send(b"/model\r");
    pty.wait(b"Select a model");
    // The current model is on a later row, possibly in another pty read.
    pty.wait(b"current");
    let start = pty.raw.len();
    pty.send(b"\r");
    // The picker repaints before the model control releases and reacquires raw input.
    pty.wait(b"switched to ");
    pty.wait(b"\x1b[6n");
    pty.wait("❯ ".as_bytes());
    assert!(!pty.raw[start..]
        .windows(6)
        .any(|bytes| bytes == b"\x1b[?25l"));
    pty.send(b"after model picker\r");
    let (mut stream, body) = pty.request(&listener);
    assert_eq!(body["model"], "gpt-6.2-sol");
    assert_eq!(body["reasoning"]["effort"], "high");
    assert!(body.to_string().contains("after model picker"), "{body}");
    respond(&mut stream, false);
    pty.wait(b"\x1b[?2004h");
    pty.send(b"/exit\r");
}

#[test]
fn pty_idle_interrupt_hint_is_dim_and_clear_keeps_the_fresh_editor() {
    let directory = tempfile::tempdir().unwrap();
    let mut command = command(&directory, "chat");
    command
        .env("OPENAI_API_KEY", "offline-key")
        .env_remove("NO_COLOR");
    let mut pty = Pty::start(&mut command);
    pty.wait("❯ ".as_bytes());
    pty.send(b"discard draft\x03");
    pty.wait(b"\x1b[?2004h");
    assert!(String::from_utf8_lossy(&pty.raw)
        .contains("\x1b[2m  (Ctrl-C again to exit, or Ctrl-D)\x1b[0m"));
    pty.send(b"kept");
    pty.wait("❯ kept".as_bytes());
    pty.send(b"\x0c");
    pty.wait(b"\x1b[H\x1b[2J");
    pty.send(b"more");
    pty.wait("❯ keptmore".as_bytes());
    pty.send(b"\x15/exit\r");
}

#[test]
fn pty_exec_cancellation_prints_trace_and_accepts_followup_without_reset() {
    let directory = tempfile::tempdir().unwrap();
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    listener.set_nonblocking(true).unwrap();
    let mut command = command(&directory, "chat");
    command.env("OPENAI_API_KEY", "offline-key").env(
        "REAGENT_OPENAI_BASE_URL",
        format!("http://{}", listener.local_addr().unwrap()),
    );
    let mut pty = Pty::start(&mut command);
    pty.wait("❯ ".as_bytes());
    pty.send(b"run a command\r");
    let (mut stream, _) = pty.request(&listener);
    let response = json!({"id":"exec-fixture","status":"completed","model":"gpt-6-luna","output":[{"type":"function_call","id":"item-exec","call_id":"call-exec","name":"exec","arguments":json!({"argv":["sh","-c","printf started > exec-started; sleep 30"],"cwd":"."}).to_string()}],"usage":{"input_tokens":13,"output_tokens":3}}).to_string();
    write!(stream, "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{response}", response.len()).unwrap();
    stream.flush().unwrap();
    pty.wait(b"running sh");
    // The activity line precedes process creation; cancel only after the command has started.
    let deadline = Instant::now() + Duration::from_secs(5);
    while !directory.path().join("exec-started").exists() {
        assert!(Instant::now() < deadline, "exec never started");
        pty.pump();
    }
    pty.send(b"\x03");
    pty.wait(b"\x1b[?2004h");
    let output = String::from_utf8_lossy(&pty.raw);
    let trace = output.find("trace: ").unwrap();
    let prompt = output[..trace].rfind("❯ ").unwrap();
    assert!(output[prompt..trace].starts_with("❯ \r\n"), "{output}");
    assert!(!output[..trace].contains("(blocked) ❯"), "{output}");
    assert_cancelled_trace_restore(&output);
    assert!(!output[trace..].contains("(blocked) ❯"), "{output}");
    assert!(output.contains("effects are unknown"), "{output}");
    assert!(
        output.contains("interrupted; inspect unknown effects before continuing"),
        "{output}"
    );
    assert!(!output.contains("nothing was lost"), "{output}");
    pty.send(b"after cancelled command\r");
    let (mut stream, body) = pty.request(&listener);
    assert!(
        body.to_string().contains("after cancelled command")
            && body.to_string().contains("cancelled")
            && body.to_string().contains("unknown"),
        "{body}"
    );
    respond(&mut stream, false);
    pty.wait(b"\x1b[?2004h");
    pty.send(b"/exit\r");
}

#[test]
fn pty_model_selection_dims_picker_rules_and_reprobes_after_switching() {
    let directory = tempfile::tempdir().unwrap();
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    listener.set_nonblocking(true).unwrap();
    let mut command = command(&directory, "chat");
    command.args(["--model", "gpt-6-luna"]);
    command
        .env("OPENAI_API_KEY", "offline-key")
        .env_remove("NO_COLOR")
        .env(
            "REAGENT_OPENAI_BASE_URL",
            format!("http://{}", listener.local_addr().unwrap()),
        );
    let mut pty = Pty::start(&mut command);
    pty.wait("❯ ".as_bytes());
    pty.send(b"/model\r");
    pty.wait(b"Select a model");
    let raw = String::from_utf8_lossy(&pty.raw);
    let header = raw.rfind("Select a model").unwrap();
    let frame = raw[..header].rfind("\x1b[J").unwrap();
    assert!(raw[frame..].starts_with("\x1b[J\x1b[2m─"), "{raw}");
    pty.send(b"\x1b[B\r");
    pty.wait(b"\x1b[6n");
    assert!(String::from_utf8_lossy(&pty.raw).contains("switched to "));
    pty.send(b"after selected model\r");
    let (mut stream, body) = pty.request(&listener);
    assert_ne!(body["model"], "gpt-6-luna");
    assert!(body.to_string().contains("after selected model"), "{body}");
    respond(&mut stream, false);
    pty.wait(b"\x1b[?2004h");
    pty.send(b"/exit\r");
}

#[test]
fn pty_plan_choices_require_consent_and_scope_implementation_history() {
    for (keys, choice, read_only) in [
        (b"\r".as_slice(), "keep", false),
        (b"1".as_slice(), "keep", false),
        (b"typed feedback".as_slice(), "keep", false),
        (b"\x1b".as_slice(), "keep", false),
        (b"\x1b[A\x1b[A\r".as_slice(), "here", false),
        (b"\x1b[A\r".as_slice(), "fresh", false),
        (b"\x1b[A\x1b[A\r".as_slice(), "here", true),
        (b"\x1b[A\r".as_slice(), "fresh", true),
    ] {
        let directory = tempfile::tempdir().unwrap();
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        listener.set_nonblocking(true).unwrap();
        let mut command = command(&directory, "chat");
        command
            .env("OPENAI_API_KEY", "offline-key")
            .env(
                "REAGENT_OPENAI_BASE_URL",
                format!("http://{}", listener.local_addr().unwrap()),
            )
            .arg("--plan");
        if read_only {
            command.arg("--read-only");
        }
        let mut pty = Pty::start(&mut command);
        pty.wait("❯ ".as_bytes());
        pty.send(b"original planning request\r");
        let (mut stream, body) = pty.request(&listener);
        pty.send(b"stale queued input\r");
        pty.wait(b"  queued");
        let plan = "  keep this indentation\ncheck the workspace";
        respond_with(
            &mut stream,
            body["stream"].as_bool().unwrap_or(false),
            &format!("<plan>\n{plan}\n</plan>"),
            13,
        );
        pty.wait(b"Plan ready");
        // The choices follow the picker's header, and a slow host can deliver them later.
        pty.wait("❯ 3  Keep planning".as_bytes());
        let frame = String::from_utf8_lossy(&pty.raw);
        assert!(frame.contains("❯ 3  Keep planning"), "{choice}: {frame}");
        assert!(frame.contains("esc keep planning"), "{choice}: {frame}");
        assert!(listener.accept().is_err(), "typeahead implemented the plan");
        pty.send(keys);
        if choice == "keep" {
            pty.wait(b"kept planning");
            pty.wait(b"\x1b[?2004h");
            assert!(
                listener.accept().is_err(),
                "non-consent started implementation"
            );
            pty.send(b"fresh followup\r");
        }
        let (mut stream, body) = pty.request(&listener);
        let encoded = body.to_string();
        assert!(!encoded.contains("stale queued input"), "{choice}: {body}");
        if read_only {
            assert!(
                !body["tools"]
                    .as_array()
                    .unwrap()
                    .iter()
                    .any(|tool| tool["name"] == "write_file" || tool["name"] == "exec"),
                "SetPlan(false) must not lift launch read-only: {body}"
            );
        }
        if choice == "fresh" {
            assert!(!encoded.contains("original planning request"), "{body}");
            assert!(
                encoded.contains("workspace may have changed since; check what you rely on."),
                "{body}"
            );
            assert!(encoded.contains(plan.split('\n').next().unwrap()), "{body}");
            assert!(!encoded.contains("<plan>"), "{body}");
        } else if choice == "here" {
            assert!(pty
                .raw
                .windows(b"Implement the plan.\r\n".len())
                .any(|bytes| bytes == b"Implement the plan.\r\n"));
            assert!(encoded.contains("original planning request"), "{body}");
            assert!(encoded.contains("Implement the plan."), "{body}");
            assert!(
                encoded.contains("plan mode ended before this message"),
                "{body}"
            );
        } else {
            assert!(encoded.contains("fresh followup"), "{body}");
            assert!(
                encoded.contains("plan mode is on for this message"),
                "{body}"
            );
        }
        respond(&mut stream, body["stream"].as_bool().unwrap_or(false));
        pty.wait(b"\x1b[?2004h");
        pty.send(b"/exit\r");
    }
}

#[test]
fn pty_shell_streams_above_the_draft_and_interrupt_discards_typeahead() {
    use std::os::fd::AsRawFd;
    for interrupt in [false, true] {
        let directory = tempfile::tempdir().unwrap();
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        listener.set_nonblocking(true).unwrap();
        let mut command = command(&directory, "chat");
        command.env("OPENAI_API_KEY", "offline-key").env(
            "REAGENT_OPENAI_BASE_URL",
            format!("http://{}", listener.local_addr().unwrap()),
        );
        let mut pty = Pty::start(&mut command);
        pty.wait("❯ ".as_bytes());
        let command = if interrupt {
            b"!printf 'shell helper ready\\n'; exec sleep 20\r".as_slice()
        } else {
            // The command waits for the test, not a timer, so slow hosts keep the same order.
            b"!printf 'shell helper ready\\n'; printf 'raw \\377 line\\n'; while [ ! -e release ]; do sleep .05; done; printf 'last line'\r".as_slice()
        };
        pty.send(command);
        pty.wait(b"shell helper ready\x1b[");
        pty.send(b"draft while shell runs");
        pty.wait("❯ draft while shell runs".as_bytes());
        let size = libc::winsize {
            ws_row: 24,
            ws_col: 60,
            ws_xpixel: 0,
            ws_ypixel: 0,
        };
        assert_eq!(
            unsafe {
                libc::ioctl(
                    pty.terminal.as_ref().unwrap().as_raw_fd(),
                    libc::TIOCSWINSZ,
                    &size,
                )
            },
            0
        );
        pty.wait("─".repeat(60).as_bytes());
        if interrupt {
            pty.send(b"\r");
            pty.wait(b"  queued");
            pty.send(b"\x03");
            pty.wait(b"interrupted after");
            pty.wait(b"\x1b[?2004h");
            assert!(listener.accept().is_err());
            pty.send(b"new question\r");
            pty.wait(b"error: the last run ended with effect_unknown");
            assert!(listener.accept().is_err());
            let sessions = directory.path().join(if cfg!(target_os = "macos") {
                "Library/Caches/reagent/sessions"
            } else {
                "cache/reagent/sessions"
            });
            let checkpoint = std::fs::read_dir(sessions)
                .unwrap()
                .next()
                .unwrap()
                .unwrap()
                .path()
                .join("checkpoint.json");
            let saved: Value = serde_json::from_slice(&std::fs::read(checkpoint).unwrap()).unwrap();
            assert_eq!(saved["state"]["blocked"], "effect_unknown");
            assert_eq!(saved["state"]["history"][0]["kind"], "shell");
            assert_eq!(saved["state"]["history"][0]["shell"]["interrupted"], true);
            assert!(saved["state"]["history"][0]["shell"]["output"]
                .as_str()
                .unwrap()
                .contains("shell helper ready"));
            pty.wait(b"\x1b[?2004h");
            pty.send(b"/reset\r");
            pty.wait(b"fresh session; the conversation so far is no longer sent");
            pty.wait(b"\x1b[?2004h");
            pty.send(b"after explicit recovery\r");
        } else {
            std::fs::write(directory.path().join("release"), "").unwrap();
            pty.wait(b"last line");
            pty.wait(b"\x1b[?2004h");
            assert!(pty
                .raw
                .windows("raw \u{fffd} line".len())
                .any(|line| line == "raw \u{fffd} line".as_bytes()));
            pty.send(b"\r");
        }
        let (mut stream, body) = pty.request(&listener);
        let encoded = body.to_string();
        if interrupt {
            assert!(!encoded.contains("draft while shell runs"), "{body}");
            assert!(!encoded.contains("new question"), "{body}");
            assert!(!encoded.contains("user_shell_command"), "{body}");
            assert!(encoded.contains("after explicit recovery"), "{body}");
        } else {
            assert!(encoded.contains("user_shell_command"), "{body}");
            assert!(encoded.contains("shell helper ready"), "{body}");
            assert!(encoded.contains("draft while shell runs"), "{body}");
            assert!(encoded.contains("last line"), "{body}");
        }
        respond(&mut stream, body["stream"].as_bool().unwrap_or(false));
        pty.wait(b"\x1b[?2004h");
        pty.send(b"/exit\r");
    }
}

#[test]
fn pty_editor_hands_off_cooked_stdio_and_restores_before_preview_or_error() {
    for (mode, stdout_tty) in [
        ("accept", true),
        ("accept", false),
        ("empty", true),
        ("nonzero", true),
        ("missing", true),
    ] {
        let directory = tempfile::tempdir().unwrap();
        let script = directory.path().join("editor.py");
        std::fs::write(&script, r#"import os,sys,termios,stat
mode,stdout_tty,path=sys.argv[1:]
assert all(os.isatty(fd) for fd in (0,2))
assert os.isatty(1)==(stdout_tty=='true')
assert termios.tcgetattr(0)[3] & termios.ICANON
assert os.open('/dev/tty',os.O_RDONLY)>=0
assert stat.S_IMODE(os.stat(path).st_mode)==0o600
assert open(path,'rb').read()==b''
sys.stderr.write('editor cooked stdio ready\n');sys.stderr.flush()
if mode=='nonzero':sys.exit(7)
open(path,'wb').write(b'\t \n' if mode=='empty' else b'edited \xff text\nline2\nline3\nline4\nline5\nline6\n')
"#).unwrap();
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        listener.set_nonblocking(true).unwrap();
        let mut command = command(&directory, "chat");
        command
            .env("OPENAI_API_KEY", "offline-key")
            .env(
                "REAGENT_OPENAI_BASE_URL",
                format!("http://{}", listener.local_addr().unwrap()),
            )
            .env(
                "VISUAL",
                if mode == "missing" {
                    "missing-editor".into()
                } else {
                    format!("python3 {} {mode} {stdout_tty}", script.display())
                },
            )
            .env_remove("NO_COLOR")
            .env("TERM", "xterm-256color");
        let mut pty = Pty::start_output(&mut command, stdout_tty);
        pty.wait("❯ ".as_bytes());
        let start = pty.raw.len();
        let mut next_sent = false;
        pty.send(b"/edit\r");
        let marker = match mode {
            "accept" => "  · … 1 more lines",
            "empty" => "nothing to send",
            "nonzero" => "error: run editor: command exited with status 7",
            _ => "error: run editor: executable not found",
        };
        pty.wait(marker.as_bytes());
        let raw = String::from_utf8_lossy(&pty.raw[start..]);
        let release = raw.find("\x1b[?2004l").unwrap();
        let restore = raw[release..].find("\x1b[?2004h").unwrap() + release;
        assert!(restore < raw.find(marker).unwrap(), "{mode}: {raw}");
        if mode != "missing" {
            assert!(raw.contains("editor cooked stdio ready"), "{raw}");
        }
        if mode == "accept" {
            assert!(raw.contains("\x1b[2m  · edited � text\x1b[0m"), "{raw}");
            let (mut stream, body) = pty.request(&listener);
            assert!(body.to_string().contains("edited � text"), "{body}");
            // Backpressure makes the pipe/PTY ordering boundary deterministic.
            let reply = if stdout_tty {
                "editor reply".into()
            } else {
                "x".repeat(128 * 1024)
            };
            respond_with(
                &mut stream,
                body["stream"].as_bool().unwrap_or(false),
                &reply,
                13,
            );
            if !stdout_tty {
                use std::os::fd::AsRawFd;
                let deadline = Instant::now() + Duration::from_secs(5);
                let mut pipe = libc::pollfd {
                    fd: pty.child.stdout.as_ref().unwrap().as_raw_fd(),
                    events: libc::POLLIN,
                    revents: 0,
                };
                while unsafe { libc::poll(&mut pipe, 1, 0) } == 0 {
                    assert!(
                        Instant::now() < deadline,
                        "reply pipe never became readable"
                    );
                    pty.pump();
                }
                // Snapshot the PTY bytes already queued when the reply is observable,
                // rather than waiting for the later read_line bracketed-paste marker.
                let mut terminal = libc::pollfd {
                    fd: pty.terminal.as_ref().unwrap().as_raw_fd(),
                    events: libc::POLLIN,
                    revents: 0,
                };
                while unsafe { libc::poll(&mut terminal, 1, 0) } > 0 {
                    pty.pump();
                }
                let output = String::from_utf8_lossy(&pty.raw);
                assert!(
                    output.contains("0 tool calls"),
                    "pipe exposed a reply before its terminal summary: {output}"
                );
                assert!(
                    output.ends_with("\x1b[22;3H\x1b[?2026l"),
                    "pipe exposed a reply without a completed prompt frame: {output}"
                );
                let summary = output.find("0 tool calls").unwrap();
                let caret = output[..summary].rfind("0% of context").unwrap();
                assert!(
                    !output[caret..summary].contains("\x1b[?2026l"),
                    "result exposed the idle pane before its summary: {output}"
                );
                assert!(
                    output[summary..].contains("\x1b[?2026l"),
                    "result never published its final pane: {output}"
                );
                pty.send(b"next ordinary question\r");
                next_sent = true;
                let mut bytes = vec![0; reply.len() + 1];
                pty.child
                    .stdout
                    .as_mut()
                    .unwrap()
                    .read_exact(&mut bytes)
                    .unwrap();
                assert_eq!(bytes, format!("{reply}\n").as_bytes());
            }
            pty.wait(b"\x1b[?2004h");
        } else {
            pty.wait(b"\x1b[?2004h");
            assert!(listener.accept().is_err());
        }
        if !next_sent {
            pty.send(b"next ordinary question\r");
        }
        let (mut stream, body) = pty.request(&listener);
        assert!(
            body.to_string().contains("next ordinary question"),
            "{body}"
        );
        respond(&mut stream, body["stream"].as_bool().unwrap_or(false));
        pty.wait(b"\x1b[?2004h");
        pty.send(b"/exit\r");
    }
}

#[test]
fn pty_retry_notice_separates_the_redirected_reply_before_the_summary() {
    let directory = tempfile::tempdir().unwrap();
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    listener.set_nonblocking(true).unwrap();
    let mut command = command(&directory, "chat");
    command
        .env_remove("NO_COLOR")
        .env("TERM", "xterm-256color")
        .env("OPENAI_API_KEY", "offline-key")
        .env(
            "REAGENT_OPENAI_BASE_URL",
            format!("http://{}", listener.local_addr().unwrap()),
        )
        .args(["--model-retry-window", "3s"]);
    let mut pty = Pty::start_output(&mut command, false);
    pty.wait("❯ ".as_bytes());
    pty.send(b"retry this request\r");
    let (mut failed, _) = pty.request(&listener);
    failed.write_all(b"HTTP/1.1 503 Service Unavailable\r\nContent-Length: 2\r\nRetry-After: 0\r\nConnection: close\r\n\r\n{}").unwrap();
    drop(failed);
    let (mut stream, body) = pty.request(&listener);
    respond(&mut stream, body["stream"].as_bool().unwrap_or(false));
    pty.wait(b"0 tool calls");
    let note = pty
        .raw
        .windows(b"model attempt 1 failed".len())
        .position(|bytes| bytes == b"model attempt 1 failed")
        .unwrap();
    let summary = pty.raw[note..]
        .windows(b"0 tool calls".len())
        .position(|bytes| bytes == b"0 tool calls")
        .unwrap()
        + note;
    assert!(
        pty.raw[note..summary]
            .windows(b"\x1b[20;1H\x1b[r".len())
            .any(|bytes| bytes == b"\x1b[20;1H\x1b[r"),
        "{}",
        String::from_utf8_lossy(&pty.raw)
    );
    pty.wait(b"\x1b[?2004h");
    pty.send(b"next question\r");
    let (mut stream, body) = pty.request(&listener);
    assert!(body.to_string().contains("next question"), "{body}");
    respond(&mut stream, body["stream"].as_bool().unwrap_or(false));
    pty.wait(b"\x1b[?2004h");
    pty.send(b"/exit\r");
}

#[test]
fn pty_dumb_invalid_utf8_does_not_swallow_interrupt_or_the_next_question() {
    for invalid in [
        b"\xff".as_slice(),
        b"\x80",
        b"\xe2",
        b"\xe2\x82",
        b"\xf0\x9f",
    ] {
        let directory = tempfile::tempdir().unwrap();
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        listener.set_nonblocking(true).unwrap();
        let mut command = command(&directory, "chat");
        command
            .env("TERM", "dumb")
            .env("OPENAI_API_KEY", "offline-key")
            .env(
                "REAGENT_OPENAI_BASE_URL",
                format!("http://{}", listener.local_addr().unwrap()),
            );
        let mut pty = Pty::start(&mut command);
        pty.wait(b"> ");
        pty.send(invalid);
        pty.send(b"\x03");
        // No subsequent keystrokes may be needed to finish an invalid rune.
        pty.wait(b"(Ctrl-C again to exit, or Ctrl-D)");
        assert!(listener.accept().is_err());
        pty.send(b"next ordinary question\r");
        let (mut stream, body) = pty.request(&listener);
        let user = body["input"]
            .as_array()
            .unwrap()
            .iter()
            .rev()
            .find(|entry| entry["role"] == "user")
            .unwrap();
        assert_eq!(user["content"][0]["text"], "next ordinary question");
        respond(&mut stream, body["stream"].as_bool().unwrap_or(false));
        pty.wait(b"> ");
        pty.send(b"/exit\r");
    }
}

#[test]
fn pty_dumb_invalid_utf8_preserves_enter_and_eof() {
    for invalid in [
        b"\xff".as_slice(),
        b"\x80",
        b"\xe2",
        b"\xe2\x82",
        b"\xf0\x9f",
    ] {
        let directory = tempfile::tempdir().unwrap();
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        listener.set_nonblocking(true).unwrap();
        let mut command = command(&directory, "chat");
        command
            .env("TERM", "dumb")
            .env("OPENAI_API_KEY", "offline-key")
            .env(
                "REAGENT_OPENAI_BASE_URL",
                format!("http://{}", listener.local_addr().unwrap()),
            );
        let mut pty = Pty::start(&mut command);
        pty.wait(b"> ");
        pty.send(invalid);
        pty.send(b"\r");
        let (mut stream, body) = pty.request(&listener);
        let user = body["input"]
            .as_array()
            .unwrap()
            .iter()
            .rev()
            .find(|entry| entry["role"] == "user")
            .unwrap();
        assert_eq!(user["content"][0]["text"], "�".repeat(invalid.len()));
        respond(&mut stream, body["stream"].as_bool().unwrap_or(false));
        pty.wait(b"> ");
        pty.send(invalid);
        // Ctrl-D is ignored on nonempty input, then exits after Ctrl-U clears it.
        pty.send(b"\x04\x15\x04");
        let deadline = Instant::now() + Duration::from_secs(5);
        loop {
            if let Some(status) = pty.child.try_wait().unwrap() {
                assert!(status.success(), "{status}");
                break;
            }
            assert!(
                Instant::now() < deadline,
                "Ctrl-D did not exit the fallback editor"
            );
            pty.pump();
        }
        assert!(listener.accept().is_err());
    }
}

#[test]
fn pty_dumb_paste_normalizes_split_crlf_and_accepts_the_following_turn() {
    let directory = tempfile::tempdir().unwrap();
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    listener.set_nonblocking(true).unwrap();
    let mut command = command(&directory, "chat");
    command
        .env("TERM", "dumb")
        .env("OPENAI_API_KEY", "offline-key")
        .env(
            "REAGENT_OPENAI_BASE_URL",
            format!("http://{}", listener.local_addr().unwrap()),
        );
    let mut pty = Pty::start(&mut command);
    pty.wait(b"> ");
    pty.send(b"\x1b[200~a\r");
    pty.wait("a↵".as_bytes());
    pty.send("\nb\rc\nd\t界\x1b[201~".as_bytes());
    pty.wait("a↵b↵c↵d⇥界".as_bytes());
    assert!(listener.accept().is_err(), "paste submitted before Enter");
    pty.send(b"\r\n");
    let (mut stream, body) = pty.request(&listener);
    let user = body["input"]
        .as_array()
        .unwrap()
        .iter()
        .rev()
        .find(|entry| entry["role"] == "user")
        .unwrap();
    assert_eq!(user["content"][0]["text"], "a\nb\nc\nd\t界");
    respond(&mut stream, body["stream"].as_bool().unwrap_or(false));
    pty.wait(b"> ");
    pty.send(b"following question\r\n");
    let (mut stream, body) = pty.request(&listener);
    let user = body["input"]
        .as_array()
        .unwrap()
        .iter()
        .rev()
        .find(|entry| entry["role"] == "user")
        .unwrap();
    assert_eq!(user["content"][0]["text"], "following question");
    respond(&mut stream, body["stream"].as_bool().unwrap_or(false));
    pty.wait(b"> ");
    pty.send(b"/exit\r");
}

#[test]
fn pty_backend_cancellation_withdraws_workspace_picker_without_input_and_reset_registers_successor()
{
    let directory = tempfile::tempdir().unwrap();
    let destination = tempfile::tempdir().unwrap();
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    listener.set_nonblocking(true).unwrap();
    let mut command = command(&directory, "chat");
    command.env("OPENAI_API_KEY", "offline-key").env(
        "REAGENT_OPENAI_BASE_URL",
        format!("http://{}", listener.local_addr().unwrap()),
    );
    let mut pty = Pty::start(&mut command);
    pty.wait("❯ ".as_bytes());
    pty.send(b"first consent\r");
    let (mut stream, _) = pty.request(&listener);
    let consent = |stream: &mut TcpStream, id: &str| {
        let response = json!({"id":id,"object":"response","status":"completed","model":"gpt-6.2-sol","output":[{"type":"function_call","call_id":id,"name":"request_workspace_access","arguments":json!({"path":destination.path()}).to_string()}],"usage":{"input_tokens":13,"output_tokens":3}}).to_string();
        write!(stream, "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{response}", response.len()).unwrap();
        stream.flush().unwrap();
    };
    consent(&mut stream, "cancelled-consent");
    pty.wait(b"Workspace consent");
    assert_eq!(
        unsafe { libc::kill(pty.child.id() as i32, libc::SIGINT) },
        0
    );
    pty.wait(b"cancelled");
    pty.wait(b"\x1b[?2004h");
    assert!(
        listener.accept().is_err(),
        "withdrawn consent must not start another model request"
    );
    pty.send(b"/reset\r");
    pty.wait(b"fresh session; the conversation so far is no longer sent");
    pty.wait(b"\x1b[?2004h");
    pty.send(b"successor consent\r");
    let (mut stream, _) = pty.request(&listener);
    consent(&mut stream, "successor-consent");
    pty.wait(b"Workspace consent");
    pty.send(b"\x1b[A\r");
    let (mut stream, body) = pty.request(&listener);
    assert!(
        !body.to_string().contains("permission_required"),
        "successor needs its own human registration: {body}"
    );
    assert!(!body.to_string().contains("permission_denied"), "{body}");
    assert!(body.to_string().contains("approved"), "{body}");
    assert!(!body.to_string().contains("first consent"), "{body}");
    respond(&mut stream, false);
    pty.wait(b"\x1b[?2004h");
    pty.send(b"/exit\r");
}

#[test]
fn pty_ctrl_c_cancels_manual_compaction_and_discards_typeahead_without_cancelling_next_run() {
    let directory = tempfile::tempdir().unwrap();
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    listener.set_nonblocking(true).unwrap();
    let mut command = command(&directory, "chat");
    command.env("OPENAI_API_KEY", "offline-key").env(
        "REAGENT_OPENAI_BASE_URL",
        format!("http://{}", listener.local_addr().unwrap()),
    );
    let mut pty = Pty::start(&mut command);
    pty.wait("❯ ".as_bytes());
    pty.send(b"original task\r");
    let (mut stream, _) = pty.request(&listener);
    respond(&mut stream, false);
    pty.wait(b"\x1b[?2004h");
    pty.send(b"/compact -v focus\r");
    let (_summary, body) = pty.request(&listener);
    assert!(
        body.to_string().contains("Write a handoff summary"),
        "{body}"
    );
    assert!(body.to_string().contains("focus"), "{body}");
    pty.send(b"discard compact typeahead\r");
    pty.wait(b"  queued");
    pty.send(b"\x03");
    pty.wait(b"control not applied:");
    pty.wait(b"\x1b[?2004h");
    let trace_root = directory.path().join(if cfg!(target_os = "macos") {
        "Library/Caches/reagent/runs"
    } else {
        "cache/reagent/runs"
    });
    let records = cli_trace_records(&trace_root);
    let failed = records
        .iter()
        .find(|record| record["type"] == "compaction.failed")
        .unwrap();
    assert_eq!(failed["data"]["status"], "cancelled");
    let operation = failed["run_id"].as_str().unwrap();
    assert!(records
        .iter()
        .any(|record| record["run_id"] == operation && record["type"] == "api.attempt.started"));
    assert!(records
        .iter()
        .any(|record| record["run_id"] == operation && record["type"] == "api.attempt.finished"));
    pty.send(b"/trace\r");
    pty.wait(operation.as_bytes());
    pty.wait(b"\x1b[?2004h");
    assert!(listener.accept().is_err());
    pty.send(b"new explicit turn\r");
    let (mut stream, body) = pty.request(&listener);
    assert!(body.to_string().contains("original task"), "{body}");
    assert!(body.to_string().contains("new explicit turn"), "{body}");
    assert!(
        !body.to_string().contains("discard compact typeahead"),
        "{body}"
    );
    assert!(
        !body.to_string().contains("Write a handoff summary"),
        "{body}"
    );
    respond(&mut stream, false);
    pty.wait(b"\x1b[?2004h");
    pty.send(b"/exit\r");
}

#[test]
fn pty_full_consent_receipt_ledger_cancels_the_run_instead_of_reopening_the_picker() {
    for checkpoint_enabled in [false, true] {
        let directory = tempfile::tempdir().unwrap();
        let destination = tempfile::tempdir().unwrap();
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        listener.set_nonblocking(true).unwrap();
        let arguments = json!({"path":destination.path()}).to_string();
        let mut command = command(&directory, "chat");
        command.env("TERM", "dumb");
        if checkpoint_enabled {
            command.env("OPENAI_API_KEY", "offline-key").env(
                "REAGENT_OPENAI_BASE_URL",
                format!("http://{}", listener.local_addr().unwrap()),
            );
        } else {
            let script = directory.path().join("script.json");
            std::fs::write(&script, serde_json::to_vec(&json!([
                {"blocks":[{"kind":"tool_call","call":{"call_id":"capacity","name":"request_workspace_access","arguments":arguments}}]},
                {"blocks":[{"kind":"text","text":"must not silently continue"}]}
            ])).unwrap()).unwrap();
            command.arg("--scripted").arg(script);
        }
        let mut pty = Pty::start(&mut command);
        pty.wait(b"> ");
        for index in 0..255 {
            pty.send(b"/plan\r");
            pty.wait(if index % 2 == 0 {
                b"plan mode on:"
            } else {
                b"plan mode off"
            });
            pty.wait(b"\x1b[?2004h");
        }
        pty.send(b"ask at capacity\r");
        if checkpoint_enabled {
            let (mut stream, _) = pty.request(&listener);
            let response = json!({"id":"capacity","object":"response","status":"completed","model":"gpt-6.2-sol","output":[{"type":"function_call","call_id":"capacity","name":"request_workspace_access","arguments":arguments}],"usage":{"input_tokens":13,"output_tokens":3}}).to_string();
            write!(stream, "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{response}", response.len()).unwrap();
            stream.flush().unwrap();
        }
        pty.wait(b"Workspace consent");
        pty.send(b"\r");
        pty.wait(b"workspace consent receipt/input capacity exhausted; cancelling this Run");
        if checkpoint_enabled {
            pty.wait(b"stop and resume with reagent chat --resume");
        } else {
            pty.wait(b"Checkpoints are disabled, so it cannot be resumed");
        }
        pty.wait(b"cancelled");
        pty.wait(b"\x1b[?2004h");
        assert!(listener.accept().is_err());
        assert!(!String::from_utf8_lossy(&pty.raw).contains("must not silently continue"));
        assert!(!String::from_utf8_lossy(&pty.raw).contains("your next message continues"));
        pty.send(b"/exit\r");
    }
}

#[test]
fn pty_sigint_reaches_the_admitted_shell_flag_and_reset_does_not_retarget_it() {
    let directory = tempfile::tempdir().unwrap();
    let script = directory.path().join("script.json");
    std::fs::write(
        &script,
        br#"[{"blocks":[{"kind":"text","text":"after actual SIGINT"}]}]"#,
    )
    .unwrap();
    let mut command = command(&directory, "chat");
    command.arg("--scripted").arg(script);
    let mut pty = Pty::start(&mut command);
    pty.wait("❯ ".as_bytes());
    pty.send(b"!printf '%s%s\\n' signal- ready; sleep 30\r");
    pty.wait(b"signal-ready");
    assert_eq!(
        unsafe { libc::kill(pty.child.id() as i32, libc::SIGINT) },
        0
    );
    pty.wait(b"interrupted after");
    pty.wait(b"\x1b[?2004h");
    assert!(String::from_utf8_lossy(&pty.raw).contains("(blocked)"));
    pty.send(b"/reset\r");
    pty.wait(b"fresh session; the conversation so far is no longer sent");
    pty.wait(b"\x1b[?2004h");
    pty.send(b"new explicit turn\r");
    pty.wait(b"after actual SIGINT");
    pty.wait(b"\x1b[?2004h");
    pty.send(b"/exit\r");
}

#[test]
fn pty_newline_free_shell_output_progresses_before_release_and_keeps_raw_history() {
    let directory = tempfile::tempdir().unwrap();
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    listener.set_nonblocking(true).unwrap();
    let mut command = command(&directory, "chat");
    command.env("OPENAI_API_KEY", "offline-key").env(
        "REAGENT_OPENAI_BASE_URL",
        format!("http://{}", listener.local_addr().unwrap()),
    );
    let mut pty = Pty::start(&mut command);
    pty.wait("❯ ".as_bytes());
    pty.send(b"!printf '%04096d' 0; while [ ! -e release ]; do sleep 0.01; done; printf '%s%s\\n' LONG- DONE\r");
    pty.wait("⟪shell line continues⟫".as_bytes());
    assert!(!directory.path().join("release").exists());
    assert!(!String::from_utf8_lossy(&pty.raw).contains("added to the conversation"));
    assert!(!String::from_utf8_lossy(&pty.raw).contains("LONG-DONE"));
    std::fs::write(directory.path().join("release"), "").unwrap();
    pty.wait(b"LONG-DONE");
    pty.wait(b"added to the conversation");
    pty.wait(b"\x1b[?2004h");
    pty.send(b"ordinary after long line\r");
    let (mut stream, body) = pty.request(&listener);
    let encoded = body.to_string();
    assert!(
        encoded.contains(&format!("{}LONG-DONE", "0".repeat(4096))),
        "retained shell history must not contain display wrapping: {body}"
    );
    assert!(!encoded.contains("shell line continues"), "{body}");
    assert!(encoded.contains("ordinary after long line"), "{body}");
    respond(&mut stream, false);
    pty.wait(b"\x1b[?2004h");
    pty.send(b"/exit\r");
}

#[test]
fn pty_auto_startup_discloses_sharing_before_the_first_local_provider_request() {
    let directory = tempfile::tempdir().unwrap();
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    listener.set_nonblocking(true).unwrap();
    let mut command = command(&directory, "chat");
    command
        .arg("--auto")
        .env("OPENAI_API_KEY", "offline-key")
        .env(
            "REAGENT_OPENAI_BASE_URL",
            format!("http://{}", listener.local_addr().unwrap()),
        );
    let mut pty = Pty::start(&mut command);
    pty.wait(b"auto on: https://api.typesafe.ai/v1/systemone;");
    pty.wait("❯ ".as_bytes());
    assert!(
        listener.accept().is_err(),
        "startup disclosure precedes any inference"
    );
    pty.send(b"first explicit task\r");
    let (mut stream, body) = pty.request(&listener);
    assert!(body.to_string().contains("first explicit task"), "{body}");
    assert_eq!(body["model"], "gpt-6.1-sol");
    assert_eq!(body["reasoning"]["effort"], "medium");
    respond(&mut stream, false);
    pty.wait(b"\x1b[?2004h");
    pty.send(b"/exit\r");
}

fn cli_trace_records(directory: &std::path::Path) -> Vec<Value> {
    std::fs::read_dir(directory)
        .unwrap()
        .flat_map(|entry| {
            std::fs::read_to_string(entry.unwrap().path().join("events.jsonl"))
                .unwrap()
                .lines()
                .map(|line| serde_json::from_str::<Value>(line).unwrap())
                .collect::<Vec<_>>()
        })
        .collect()
}

#[test]
fn one_shot_auto_discloses_sharing_before_its_only_local_provider_request_completes() {
    let directory = tempfile::tempdir().unwrap();
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    listener.set_nonblocking(true).unwrap();
    let mut child = command(&directory, "run")
        .args(["--auto", "--recap", "explicit one-shot task"])
        .env("OPENAI_API_KEY", "offline-key")
        .env(
            "REAGENT_OPENAI_BASE_URL",
            format!("http://{}", listener.local_addr().unwrap()),
        )
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    let (mut stream, body) = request(&listener, &mut child);
    assert!(
        body.to_string().contains("explicit one-shot task"),
        "{body}"
    );
    respond(&mut stream, false);
    let output = child.wait_with_output().unwrap();
    let stderr = String::from_utf8(output.stderr).unwrap();
    assert!(output.status.success(), "{stderr}");
    assert_eq!(output.stdout, b"second turn works\n");
    assert!(
        stderr.contains("content may contain secrets and is not secret-filtered"),
        "{stderr}"
    );
    let disclosure = stderr
        .find("auto on: https://api.typesafe.ai/v1/systemone;")
        .unwrap();
    assert!(disclosure < stderr.find("✓ completed").unwrap(), "{stderr}");
    assert!(
        listener.accept().is_err(),
        "disclosure adds no inference or routing request"
    );
}
