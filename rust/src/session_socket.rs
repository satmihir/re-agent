use crate::session_api::{
    ApiError, EntryCursor, EventCursor, McpConsentApi, McpConsentReceipt, MessageOptions,
    PreviewCursor, RunRef, SessionApi, WorkspaceApprovalRef, WorkspaceConsentApi,
    WorkspaceDecision,
};
use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::io::{BufRead, BufReader, Read, Write};
use std::os::unix::fs::PermissionsExt;
use std::os::unix::net::{UnixListener, UnixStream};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

/// MAX_LINE bounds one request: the Session API's 10 MiB message as six-byte JSON escapes, plus its envelope.
const MAX_LINE: u64 = 64 << 20;

static STOP: AtomicBool = AtomicBool::new(false);

extern "C" fn stop(_: libc::c_int) {
    STOP.store(true, Ordering::Release);
}

/// Request is one line a client sends to a served Session: a Session API call by name.
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(tag = "method", content = "params", rename_all = "snake_case")]
pub enum Request {
    GetSnapshot,
    /// SendMessage admits a message with an optional host note.
    SendMessage {
        request_id: String,
        text: String,
        note: Option<String>,
    },
    /// SendMessageWithOptions admits a message with optional reply annotation opt-in.
    SendMessageWithOptions {
        request_id: String,
        text: String,
        note: Option<String>,
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        suggest_reply: bool,
    },
    Ask {
        request_id: String,
        question: String,
    },
    Steer {
        request_id: String,
        run: RunRef,
        text: String,
    },
    GetRun {
        run: RunRef,
    },
    WaitRun {
        run: RunRef,
    },
    CancelRun {
        run: RunRef,
    },
    ReadEntries {
        cursor: Option<EntryCursor>,
        limit: usize,
    },
    ReadEvents {
        cursor: EventCursor,
        limit: usize,
        wait_ms: u64,
    },
    ReadPreview {
        run: RunRef,
        cursor: Option<PreviewCursor>,
        wait_ms: u64,
    },
    /// RegisterWorkspaceConsent makes this connection the opening's human consent owner until
    /// the connection closes.
    RegisterWorkspaceConsent {
        timeout_ms: u64,
    },
    /// GetPendingWorkspaceAccess reads the pending request, only on the owner's connection.
    GetPendingWorkspaceAccess,
    /// ResolveWorkspaceAccess answers one exact pending request, only on the owner's connection.
    ResolveWorkspaceAccess {
        request_id: String,
        approval: WorkspaceApprovalRef,
        decision: WorkspaceDecision,
    },
    /// Registers the connection as the opening's MCP consent owner.
    RegisterMcpConsent(McpConsentParams),
    /// Reads the pending request only on its owning connection.
    GetPendingMcpCall(McpConsentParams),
    /// Answers one exact pending request without accepting replacement call data.
    ResolveMcpCall(McpConsentReceipt),
}

/// Empty parameters for MCP consent registration and pending-call lookup.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct McpConsentParams {}

/// Socket_path is where a served Session listens: `socket` in its private folder.
pub fn socket_path(session_id: &str) -> Result<PathBuf, ApiError> {
    crate::checkpoint::directory(session_id)
        .map(|dir| dir.join("socket"))
        .map_err(|e| api_error("invalid_argument", e))
}

/// Call sends one request to a served Session and returns its result. Each call has its own
/// connection, so a call that waits never holds up another.
pub fn call<T: DeserializeOwned>(session_id: &str, request: &Request) -> Result<T, ApiError> {
    Connection::open(session_id)?.call(request)
}

/// Connection is one connection to a served Session, held open across calls and answered in
/// order. A consent owner registered on it lasts until it is dropped.
pub struct Connection {
    session_id: String,
    stream: BufReader<UnixStream>,
}

impl Connection {
    /// Open connects to a served Session's socket.
    pub fn open(session_id: &str) -> Result<Self, ApiError> {
        let path = socket_path(session_id)?;
        let stream =
            UnixStream::connect(&path).map_err(|e| unavailable(session_id, "connect to", e))?;
        Ok(Self {
            session_id: session_id.to_owned(),
            stream: BufReader::new(stream),
        })
    }

    /// Call sends one request on this connection and waits for its result.
    pub fn call<T: DeserializeOwned>(&mut self, request: &Request) -> Result<T, ApiError> {
        let session_id = &self.session_id;
        let mut line = serde_json::to_vec(request).unwrap();
        line.push(b'\n');
        self.stream
            .get_mut()
            .write_all(&line)
            .map_err(|e| unavailable(session_id, "write to", e))?;
        let mut reply = String::new();
        self.stream
            .read_line(&mut reply)
            .map_err(|e| unavailable(session_id, "read from", e))?;
        let reply: Value = serde_json::from_str(&reply).map_err(|_| {
            api_error(
                "unavailable",
                format!("Session {session_id} closed its socket without answering"),
            )
        })?;
        if let Some(error) = reply.get("error") {
            return Err(api_error(
                code(error["code"].as_str().unwrap_or("")),
                error["message"].as_str().unwrap_or("").to_owned(),
            ));
        }
        serde_json::from_value(reply["ok"].clone()).map_err(|e| {
            api_error(
                "unavailable",
                format!("Session {session_id} answered in an unexpected shape: {e}"),
            )
        })
    }
}

fn unavailable(session_id: &str, what: &str, e: std::io::Error) -> ApiError {
    api_error(
        "unavailable",
        format!(
            "{what} Session {session_id}'s socket: {}",
            crate::errors::stable_io(&e)
        ),
    )
}

/// Serve answers requests for `api` on its socket until the Session has had no Run, control or
/// request for `idle`, or SIGINT or SIGTERM arrives; then it cancels what is live and closes.
/// It prints one JSON line naming the Session and its socket once it is listening.
pub fn serve(api: SessionApi, idle: Duration) -> Result<(), String> {
    let id = api
        .get_snapshot()
        .map_err(|e| e.message)?
        .session
        .session_id;
    let path = socket_path(&id).map_err(|e| e.message)?;
    // This process holds the Session's lease, so a socket file left here is a dead owner's.
    let _ = std::fs::remove_file(&path);
    let listener = UnixListener::bind(&path).map_err(|e| {
        format!(
            "listen on {}: {}",
            path.display(),
            crate::errors::stable_io(&e)
        )
    })?;
    std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o600))
        .map_err(|e| format!("protect the socket: {}", crate::errors::stable_io(&e)))?;
    listener
        .set_nonblocking(true)
        .map_err(|e| format!("listen: {}", crate::errors::stable_io(&e)))?;
    unsafe {
        libc::signal(libc::SIGINT, stop as *const () as libc::sighandler_t);
        libc::signal(libc::SIGTERM, stop as *const () as libc::sighandler_t);
    }
    let ready = json!({"session_id": id, "socket": path});
    let mut stdout = std::io::stdout().lock();
    let _ = writeln!(stdout, "{ready}").and_then(|_| stdout.flush());
    drop(stdout);
    let busy = Arc::new(AtomicUsize::new(0));
    let last = Arc::new(Mutex::new(Instant::now()));
    while !STOP.load(Ordering::Acquire) {
        match listener.accept() {
            Ok((stream, _)) => {
                let (api, busy, last) = (api.clone(), busy.clone(), last.clone());
                std::thread::spawn(move || answer(stream, &api, &busy, &last));
                continue;
            }
            Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => {}
            Err(e) => return Err(format!("accept: {}", crate::errors::stable_io(&e))),
        }
        std::thread::sleep(Duration::from_millis(50));
        let snapshot = api.get_snapshot().map_err(|e| e.message)?;
        if !snapshot.live_runs.is_empty() || snapshot.active_control_request_id.is_some() {
            *last.lock().unwrap() = Instant::now();
        }
        if busy.load(Ordering::Acquire) == 0 && last.lock().unwrap().elapsed() >= idle {
            break;
        }
    }
    let _ = std::fs::remove_file(&path);
    let snapshot = api.get_snapshot().map_err(|e| e.message)?;
    for run in &snapshot.live_runs {
        let _ = api.cancel_run(&run.run);
    }
    for run in &snapshot.live_runs {
        let _ = api.wait_run(&run.run);
    }
    api.close().map(|_| ()).map_err(|e| e.message)
}

/// Answer serves one connection, a request and its result per line, until the client leaves.
/// A consent owner registered on the connection is dropped with it, which withdraws its
/// pending request.
pub(crate) fn answer(
    stream: UnixStream,
    api: &SessionApi,
    busy: &AtomicUsize,
    last: &Mutex<Instant>,
) {
    let _ = stream.set_nonblocking(false);
    let mut owner = None;
    let mut mcp_owner = None;
    let Ok(mut writer) = stream.try_clone() else {
        return;
    };
    let mut reader = BufReader::new(stream);
    loop {
        let mut line = String::new();
        match (&mut reader).take(MAX_LINE + 1).read_line(&mut line) {
            Ok(0) | Err(_) => return,
            Ok(_) => {}
        }
        if line.len() as u64 > MAX_LINE {
            let _ = writer.write_all(b"{\"error\":{\"code\":\"invalid_argument\",\"message\":\"request line too large\"}}\n");
            return;
        }
        busy.fetch_add(1, Ordering::AcqRel);
        let reply = match serde_json::from_str::<Request>(&line) {
            Ok(request) => match dispatch(api, &mut owner, &mut mcp_owner, request) {
                Ok(value) => json!({"ok": value}),
                Err(e) => json!({"error": {"code": e.code, "message": e.message}}),
            },
            Err(e) => {
                json!({"error": {"code": "invalid_argument", "message": format!("not a request: {e}")}})
            }
        };
        *last.lock().unwrap() = Instant::now();
        busy.fetch_sub(1, Ordering::AcqRel);
        let mut reply = reply.to_string();
        reply.push('\n');
        if writer.write_all(reply.as_bytes()).is_err() {
            return;
        }
    }
}

fn value<T: Serialize>(result: Result<T, ApiError>) -> Result<Value, ApiError> {
    result.map(|v| serde_json::to_value(v).unwrap())
}

fn dispatch(
    api: &SessionApi,
    owner: &mut Option<WorkspaceConsentApi>,
    mcp_owner: &mut Option<McpConsentApi>,
    request: Request,
) -> Result<Value, ApiError> {
    let owned = |owner: &Option<WorkspaceConsentApi>| {
        owner.clone().ok_or_else(|| {
            api_error(
                "permission_denied",
                "only the connection that registered as workspace consent owner reads or answers workspace requests",
            )
        })
    };
    let mcp_denied = || {
        api_error("permission_denied", "only the connection that registered as MCP consent owner reads or answers MCP requests")
    };
    match request {
        Request::GetSnapshot => value(api.get_snapshot()),
        Request::SendMessage {
            request_id,
            text,
            note,
        } => value(api.send_message_with_options(
            &request_id,
            text.as_bytes(),
            MessageOptions {
                note: note.as_deref(),
                ..Default::default()
            },
        )),
        Request::SendMessageWithOptions {
            request_id,
            text,
            note,
            suggest_reply,
        } => value(api.send_message_with_options(
            &request_id,
            text.as_bytes(),
            MessageOptions {
                note: note.as_deref(),
                suggest_reply,
                ..Default::default()
            },
        )),
        Request::Ask {
            request_id,
            question,
        } => value(api.ask(&request_id, question.as_bytes())),
        Request::Steer {
            request_id,
            run,
            text,
        } => value(api.steer(&request_id, &run, text.as_bytes())),
        Request::GetRun { run } => value(api.get_run(&run)),
        Request::WaitRun { run } => value(api.wait_run(&run)),
        Request::CancelRun { run } => value(api.cancel_run(&run)),
        Request::ReadEntries { cursor, limit } => value(api.read_entries(cursor, limit)),
        Request::ReadEvents {
            cursor,
            limit,
            wait_ms,
        } => value(api.read_events(cursor, limit, wait_ms, None)),
        Request::ReadPreview {
            run,
            cursor,
            wait_ms,
        } => value(api.read_preview(&run, cursor, wait_ms, None)),
        Request::RegisterWorkspaceConsent { timeout_ms } => {
            *owner = Some(api.register_workspace_consent(timeout_ms)?);
            Ok(Value::Null)
        }
        Request::GetPendingWorkspaceAccess => value(owned(owner)?.get_pending_workspace_access()),
        Request::ResolveWorkspaceAccess {
            request_id,
            approval,
            decision,
        } => value(owned(owner)?.resolve_workspace_access(&request_id, &approval, decision)),
        Request::RegisterMcpConsent(_) => {
            *mcp_owner = Some(api.register_mcp_consent()?);
            Ok(json!({}))
        }
        Request::GetPendingMcpCall(_) => value(
            mcp_owner
                .as_ref()
                .ok_or_else(mcp_denied)?
                .get_pending_mcp_call(),
        ),
        Request::ResolveMcpCall(McpConsentReceipt {
            request_id,
            approval,
            decision,
        }) => value(mcp_owner.as_ref().ok_or_else(mcp_denied)?.resolve_mcp_call(
            &request_id,
            &approval,
            decision,
        )),
    }
}

fn api_error(code: &'static str, message: impl Into<String>) -> ApiError {
    ApiError {
        code,
        message: message.into(),
    }
}

/// Code restores an error code read off the wire to the API's own static vocabulary.
fn code(name: &str) -> &'static str {
    const CODES: &[&str] = &[
        "invalid_argument",
        "not_found",
        "busy",
        "blocked",
        "conflict",
        "cancelled",
        "closed",
        "expired",
        "not_pending",
        "cursor_expired",
        "context_too_large",
        "unsafe_context",
        "persistence_failure",
        "resource_exhausted",
        "permission_required",
        "permission_denied",
    ];
    CODES
        .iter()
        .find(|code| **code == name)
        .copied()
        .unwrap_or("unavailable")
}
