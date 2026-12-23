use super::*;
use crate::session_socket::{answer, McpConsentParams, Request};
use std::io::{BufRead, BufReader, Write};
use std::os::unix::net::UnixStream;
use std::sync::{atomic::AtomicUsize, mpsc};

const WAIT: Duration = Duration::from_secs(5);

fn review() -> McpCallReview {
    McpCallReview {
        call_id: "fixture-call".into(),
        server: "notes".into(),
        endpoint: "https://private-mcp.invalid/mcp".into(),
        auth_mode: McpAuthMode::Bearer,
        tool: "fixture".into(),
        revision: "fixture-revision".into(),
        arguments: json!({"text": "private fixture argument"}),
    }
}

struct Fixture {
    api: SessionApi,
    result: mpsc::Receiver<Result<McpConsentRequest, ApiError>>,
    _root: tempfile::TempDir,
}

impl Fixture {
    fn new(
        timeout: Duration,
        revalidate: impl Fn(&McpConsentRequest) -> bool + Send + Sync + 'static,
    ) -> Self {
        let root = tempfile::tempdir().unwrap();
        let script = root.path().join("script.json");
        std::fs::write(&script, json!([
            {"blocks":[{"kind":"tool_call","call":{"call_id":"fixture-call","name":"consent_fixture","arguments":"{}"}}]},
            {"blocks":[{"kind":"text","text":"settled"}]}
        ]).to_string()).unwrap();
        let api = open_session(SessionOptions {
            workspace: root.path().into(),
            scripted: Some(script),
            checkpoint: false,
            agents: false,
            host_tools: vec![HostTool {
                name: "consent_fixture".into(),
                description: "Exercise the consent boundary".into(),
                input_schema: json!({"type":"object"}),
                read_only: true,
            }],
            ..Default::default()
        })
        .unwrap();
        let shared = Arc::downgrade(&api.client.shared);
        let (send, result) = mpsc::channel();
        api.set_host_tools(move |_| {
            let shared = shared.upgrade().unwrap();
            let observer = {
                let state = shared.state.lock().unwrap();
                let run = state.snapshot.active_conversation_run.as_ref().unwrap();
                let index = state.find_run(run).unwrap();
                RunObserver {
                    shared: shared.clone(),
                    run_id: run.run_id.clone(),
                    index,
                    kind: RunKind::Conversation,
                    cancellation: state.commands[index]
                        .work
                        .message()
                        .unwrap()
                        .cancellation
                        .clone(),
                }
            };
            let result = if timeout == TIMEOUT {
                observer.request_mcp_consent(review(), false, &revalidate)
            } else {
                request_consent(
                    &shared,
                    &observer.run_id,
                    review(),
                    false,
                    timeout,
                    &revalidate,
                )
            };
            let _ = send.send(result);
            HostToolOutcome {
                ok: true,
                message: String::new(),
                data: Value::Null,
            }
        });
        Self {
            api,
            result,
            _root: root,
        }
    }

    fn start(&self) -> RunRef {
        self.api
            .send_message("fixture", b"exercise consent", PlanMode::Keep)
            .unwrap()
            .run
            .unwrap()
    }

    fn finish(&self, run: &RunRef) -> Result<McpConsentRequest, ApiError> {
        let result = self.result.recv_timeout(WAIT).unwrap();
        self.api.wait_run(run).unwrap();
        assert!(!self.api.get_snapshot().unwrap().mcp_consent_pending);
        result
    }

    fn pending(&self) {
        let shared = &self.api.client.shared;
        let state = shared.state.lock().unwrap();
        let (state, _) = shared
            .changed
            .wait_timeout_while(state, WAIT, |state| !pending(state))
            .unwrap();
        assert!(pending(&state), "no review became pending");
    }
}

#[test]
fn exact_approval_is_claimed_once_and_receipts_do_not_survive_reset() {
    let fixture = Fixture::new(TIMEOUT, |request| request.call == review());
    let owner = fixture.api.register_mcp_consent().unwrap();
    let run = fixture.start();
    fixture.pending();
    let pending = owner.get_pending_mcp_call().unwrap().unwrap();
    assert_eq!(pending.approval.run, run);
    assert_eq!(pending.call, review());
    let mut wrong = pending.approval.clone();
    wrong.deadline_at_ms += 1;
    assert_eq!(
        owner
            .resolve_mcp_call("decision", &wrong, McpDecision::AllowOnce)
            .unwrap_err()
            .code,
        "conflict"
    );
    let receipt = owner
        .resolve_mcp_call("decision", &pending.approval, McpDecision::AllowOnce)
        .unwrap();
    assert_eq!(fixture.finish(&run).unwrap(), pending);
    assert_eq!(
        owner
            .resolve_mcp_call("decision", &pending.approval, McpDecision::AllowOnce)
            .unwrap(),
        receipt
    );
    for (id, decision) in [
        ("decision", McpDecision::Deny),
        ("new-id", McpDecision::AllowOnce),
    ] {
        assert_eq!(
            owner
                .resolve_mcp_call(id, &pending.approval, decision)
                .unwrap_err()
                .code,
            "conflict"
        );
    }
    fixture
        .api
        .change_session(
            "reset",
            fixture.api.get_snapshot().unwrap().revision,
            SessionChange::Reset,
        )
        .unwrap();
    assert_eq!(
        fixture.api.wait_command("reset").unwrap().state,
        CommandState::Applied
    );
    assert_eq!(
        owner.get_pending_mcp_call().unwrap_err().code,
        "permission_denied"
    );
    let next = fixture.api.get_replacement().unwrap();
    let replacement_owner = next.register_mcp_consent().unwrap();
    assert_eq!(
        replacement_owner
            .resolve_mcp_call("decision", &pending.approval, McpDecision::AllowOnce)
            .unwrap_err()
            .code,
        "conflict"
    );
    next.close().unwrap();
}

#[test]
fn denied_expired_and_unowned_calls_never_reach_revalidation() {
    for (scenario, timeout) in [
        ("deny", TIMEOUT),
        ("expire", Duration::from_millis(0)),
        ("unowned", TIMEOUT),
    ] {
        let fixture = Fixture::new(timeout, |_| {
            panic!("unapproved request reached revalidation")
        });
        let owner = (scenario != "unowned").then(|| fixture.api.register_mcp_consent().unwrap());
        let run = fixture.start();
        if scenario == "deny" {
            fixture.pending();
            let owner = owner.as_ref().unwrap();
            let request = owner.get_pending_mcp_call().unwrap().unwrap();
            owner
                .resolve_mcp_call("deny", &request.approval, McpDecision::Deny)
                .unwrap();
        }
        assert_eq!(fixture.finish(&run).unwrap_err().code, "permission_denied");
    }
}

#[test]
fn allow_receipt_does_not_survive_cancellation_owner_loss_or_failed_revalidation() {
    for scenario in ["cancel", "disconnect", "stale"] {
        let (entered, waits) = mpsc::channel();
        let (release, wait_release) = mpsc::channel();
        let wait_release = Mutex::new(wait_release);
        let fixture = Fixture::new(TIMEOUT, move |_| {
            entered.send(()).unwrap();
            wait_release.lock().unwrap().recv_timeout(WAIT).unwrap();
            scenario != "stale"
        });
        let owner = fixture.api.register_mcp_consent().unwrap();
        let run = fixture.start();
        fixture.pending();
        let pending = owner.get_pending_mcp_call().unwrap().unwrap();
        owner
            .resolve_mcp_call("allow", &pending.approval, McpDecision::AllowOnce)
            .unwrap();
        waits.recv_timeout(WAIT).unwrap();
        match scenario {
            "cancel" => {
                fixture.api.cancel_run(&run).unwrap();
            }
            "disconnect" => drop(owner),
            _ => {}
        }
        release.send(()).unwrap();
        assert_eq!(fixture.finish(&run).unwrap_err().code, "permission_denied");
    }
}

fn connect(api: &SessionApi) -> (BufReader<UnixStream>, std::thread::JoinHandle<()>) {
    let (client, server) = UnixStream::pair().unwrap();
    client.set_read_timeout(Some(WAIT)).unwrap();
    client.set_write_timeout(Some(WAIT)).unwrap();
    let api = api.clone();
    let worker = std::thread::spawn(move || {
        answer(
            server,
            &api,
            &AtomicUsize::new(0),
            &Mutex::new(Instant::now()),
        )
    });
    (BufReader::new(client), worker)
}

fn wire(socket: &mut BufReader<UnixStream>, request: &Value) -> Value {
    writeln!(socket.get_mut(), "{request}").unwrap();
    let mut line = String::new();
    socket.read_line(&mut line).unwrap();
    serde_json::from_str(&line).unwrap()
}

#[test]
fn socket_owner_is_separate_from_workspace_owner_and_disconnect_withdraws() {
    let fixture = Fixture::new(TIMEOUT, |_| panic!("an unapproved call was claimed"));
    let (mut owner, owner_worker) = connect(&fixture.api);
    let (mut observer, observer_worker) = connect(&fixture.api);
    let register =
        serde_json::to_value(Request::RegisterMcpConsent(McpConsentParams::default())).unwrap();
    let pending =
        serde_json::to_value(Request::GetPendingMcpCall(McpConsentParams::default())).unwrap();
    assert_eq!(
        register,
        json!({"method":"register_mcp_consent","params":{}})
    );
    assert!(wire(
        &mut observer,
        &json!({"method":"register_workspace_consent","params":{"timeout_ms":1000}})
    )
    .get("ok")
    .is_some());
    assert_eq!(wire(&mut owner, &register), json!({"ok":{}}));
    assert_eq!(wire(&mut observer, &register)["error"]["code"], "conflict");
    let cursor = fixture.api.get_snapshot().unwrap().event_cursor;
    let run = fixture.start();
    fixture.pending();
    let data = wire(&mut owner, &pending)["ok"].clone();
    assert_eq!(data["arguments"], review().arguments);
    assert_eq!(data["endpoint"], review().endpoint);
    assert_eq!(data["auth_mode"], "bearer");
    assert_eq!(
        wire(&mut observer, &pending)["error"]["code"],
        "permission_denied"
    );
    let mut resolution = json!({"method":"resolve_mcp_call","params":{"request_id":"answer","approval":data["approval"],"decision":"allow_once"}});
    assert_eq!(
        wire(&mut observer, &resolution)["error"]["code"],
        "permission_denied"
    );
    resolution["params"]["arguments"] = json!({"replaced":true});
    assert_eq!(
        wire(&mut owner, &resolution)["error"]["code"],
        "invalid_argument"
    );
    let snapshot = wire(&mut observer, &json!({"method":"get_snapshot"}));
    assert_eq!(snapshot["ok"]["mcp_consent_pending"], true);
    let events = fixture.api.read_events(cursor, 64, 0, None).unwrap();
    for public in [snapshot, serde_json::to_value(events).unwrap()] {
        let public = public.to_string();
        assert!(
            !public.contains("private-mcp.invalid") && !public.contains("private fixture argument")
        );
        assert!(!public.contains(data["approval"]["approval_id"].as_str().unwrap()));
    }
    drop(owner);
    owner_worker.join().unwrap();
    assert_eq!(fixture.finish(&run).unwrap_err().code, "permission_denied");
    assert_eq!(wire(&mut observer, &register), json!({"ok":{}}));
    assert_eq!(wire(&mut observer, &pending), json!({"ok":null}));
    drop(observer);
    observer_worker.join().unwrap();
}
