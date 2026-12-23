use std::io::{Read, Write};
use std::os::fd::FromRawFd;
use std::process::{Command, Stdio};

#[test]
fn bracketed_paste_controls_do_not_edit_the_draft() {
    const TEXT: &str = "caféX\x7fZ\n\x1b[31mred\x1b[0m\x03end";
    if std::env::var_os("REAGENT_PASTE_FIXTURE").is_some() {
        let mut input = reagent::terminal::Input::new();
        match input.read_line("> ").unwrap() {
            reagent::terminal::Submission::Text(text) => {
                println!("RESULT:{}", serde_json::to_string(&text).unwrap())
            }
            _ => panic!("paste did not produce text"),
        }
        return;
    }
    let mut master = -1;
    let mut slave = -1;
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
    let mut master = unsafe { std::fs::File::from_raw_fd(master) };
    let slave = unsafe { std::fs::File::from_raw_fd(slave) };
    let child = Command::new(std::env::current_exe().unwrap())
        .args([
            "--exact",
            "bracketed_paste_controls_do_not_edit_the_draft",
            "--nocapture",
        ])
        .env("REAGENT_PASTE_FIXTURE", "1")
        .env("TERM", "dumb")
        .stdin(Stdio::from(slave.try_clone().unwrap()))
        .stderr(Stdio::from(slave))
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    let mut ready = Vec::new();
    while !ready.ends_with(b"> ") {
        let mut poll = libc::pollfd {
            fd: std::os::fd::AsRawFd::as_raw_fd(&master),
            events: libc::POLLIN,
            revents: 0,
        };
        assert!(
            unsafe { libc::poll(&mut poll, 1, 5000) } > 0,
            "prompt not ready"
        );
        let mut bytes = [0; 256];
        let n = master.read(&mut bytes).unwrap();
        assert!(n > 0);
        ready.extend_from_slice(&bytes[..n]);
    }
    write!(master, "\x1b[200~{TEXT}\x1b[201~\r").unwrap();
    let output = child.wait_with_output().unwrap();
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stdout)
    );
    let expected = format!("RESULT:{}", serde_json::to_string(TEXT).unwrap());
    assert!(
        String::from_utf8_lossy(&output.stdout).contains(&expected),
        "{}",
        String::from_utf8_lossy(&output.stdout)
    );
}
