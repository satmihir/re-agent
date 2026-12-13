use crate::process::{capture, CaptureDeadline, CaptureOptions, CaptureReadError, Streams};
use std::os::unix::process::CommandExt;
use std::process::Command;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Mutex, TryLockError};
use std::time::{Duration, Instant};

// One cache per process, so agents and served Sessions share what a command printed.
static CACHE: Mutex<Vec<(&'static str, String)>> = Mutex::new(Vec::new());
const LIMIT: usize = 64 * 1024;

/// Returns the credential printed by `variable`'s command, rerunning it only when the cached value was `rejected`.
pub(crate) fn token(
    variable: &'static str,
    command: &str,
    rejected: &str,
    cancellation: Option<&AtomicBool>,
    deadline: Option<Instant>,
) -> Result<String, String> {
    // Holding the lock while the command runs lets a waiting agent reuse the token instead of rerunning it.
    let mut cache = loop {
        if cancellation.is_some_and(|c| c.load(Ordering::SeqCst))
            || deadline.is_some_and(|end| Instant::now() >= end)
        {
            return Err(format!("{variable} was cancelled"));
        }
        match CACHE.try_lock() {
            Ok(guard) => break guard,
            Err(TryLockError::Poisoned(error)) => break error.into_inner(),
            Err(TryLockError::WouldBlock) => std::thread::sleep(Duration::from_millis(20)),
        }
    };
    if let Some((_, token)) = cache
        .iter()
        .find(|(name, token)| *name == variable && token != rejected)
    {
        return Ok(token.clone());
    }
    let token = run(variable, command, cancellation, deadline)?;
    cache.retain(|(name, _)| *name != variable);
    cache.push((variable, token.clone()));
    Ok(token)
}

// Errors name the variable and exit status only: stdout may hold a partial secret.
fn run(
    variable: &str,
    command: &str,
    cancellation: Option<&AtomicBool>,
    deadline: Option<Instant>,
) -> Result<String, String> {
    let seconds = crate::transport::timeout("REAGENT_KEY_COMMAND_TIMEOUT", 30)?;
    let mut end = Instant::now() + Duration::from_secs(seconds);
    if let Some(deadline) = deadline {
        end = end.min(deadline);
    }
    let mut process = Command::new("/bin/sh");
    process.arg("-c").arg(command).process_group(0);
    let result = capture(
        process,
        CaptureOptions {
            streams: Streams::Stdout,
            limit: Some(LIMIT + 1),
            head_tail: false,
            read_error: CaptureReadError::Incomplete,
            input: None,
            deadline: CaptureDeadline::At(end),
            cancellation,
            terminate: Some(crate::tool_exec::terminate_tree),
            deadline_after_exit: false,
            kill_group_on_incomplete: true,
            eof_timeout: Duration::from_secs(1),
        },
    )
    .map_err(|_| format!("{variable} could not be started"))?;
    if result.cancelled {
        return Err(format!("{variable} was cancelled"));
    }
    if result.timed_out {
        return Err(format!("{variable} did not finish within {seconds}s"));
    }
    if result.incomplete || result.cleanup_error.is_some() {
        return Err(format!("{variable} did not exit cleanly"));
    }
    let Some(status) = result.status else {
        return Err(format!("{variable} did not exit cleanly"));
    };
    if !status.success() {
        return Err(match status.code() {
            Some(code) => format!("{variable} failed with exit status {code}"),
            None => format!("{variable} was stopped by a signal"),
        });
    }
    let output = &result.output[0];
    if output.seen > LIMIT {
        return Err(format!("{variable} printed more than 64 KiB"));
    }
    let Ok(text) = std::str::from_utf8(&output.head) else {
        return Err(format!("{variable} printed a credential that is not UTF-8"));
    };
    let token = text.trim();
    if token.is_empty() {
        return Err(format!("{variable} printed no credential"));
    }
    Ok(token.to_owned())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Arc;

    #[test]
    fn cancellation_stops_a_running_command_and_its_process() {
        let directory = tempfile::tempdir().unwrap();
        let pid = directory.path().join("pid");
        let command = format!(
            "echo $$ > '{0}.tmp' && mv '{0}.tmp' '{0}'; exec sleep 30",
            pid.display()
        );
        let cancel = Arc::new(AtomicBool::new(false));
        let worker = {
            let cancel = cancel.clone();
            std::thread::spawn(move || {
                token("TEST_CANCELLED_COMMAND", &command, "", Some(&cancel), None)
            })
        };
        let deadline = Instant::now() + Duration::from_secs(10);
        while !pid.exists() {
            assert!(Instant::now() < deadline, "the command never started");
            std::thread::sleep(Duration::from_millis(10));
        }
        cancel.store(true, Ordering::SeqCst);
        let cancelled = Instant::now();
        let result = worker.join().unwrap();
        assert_eq!(result.unwrap_err(), "TEST_CANCELLED_COMMAND was cancelled");
        assert!(cancelled.elapsed() < Duration::from_secs(5));
        let pid: i32 = std::fs::read_to_string(&pid)
            .unwrap()
            .trim()
            .parse()
            .unwrap();
        assert_ne!(unsafe { libc::kill(pid, 0) }, 0, "the command still runs");
    }

    #[test]
    fn concurrent_callers_share_one_run_and_only_a_rejected_token_reruns_it() {
        const VARIABLE: &str = "TEST_SHARED_COMMAND";
        let directory = tempfile::tempdir().unwrap();
        let count = directory.path().join("count");
        let command = format!(
            "n=$(cat '{0}' 2>/dev/null || echo 0); n=$((n + 1)); echo $n > '{0}'; sleep 0.2; printf 'shared-%s' $n",
            count.display()
        );
        let callers: Vec<_> = (0..4)
            .map(|_| {
                let command = command.clone();
                std::thread::spawn(move || token(VARIABLE, &command, "", None, None).unwrap())
            })
            .collect();
        for caller in callers {
            assert_eq!(caller.join().unwrap(), "shared-1");
        }
        // Two agents rejecting the same expired token cause one rerun between them.
        assert_eq!(
            token(VARIABLE, &command, "shared-1", None, None).unwrap(),
            "shared-2"
        );
        assert_eq!(
            token(VARIABLE, &command, "shared-1", None, None).unwrap(),
            "shared-2"
        );
        assert_eq!(std::fs::read_to_string(&count).unwrap().trim(), "2");
    }
}
