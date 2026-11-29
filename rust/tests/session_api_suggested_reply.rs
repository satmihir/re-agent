use reagent::session_api::*;
use serde_json::{json, Value};

fn annotation(id: &str, arguments: Value) -> Value {
    json!({"kind":"tool_call","call":{"call_id":id,"name":"suggest_reply","arguments":arguments}})
}

fn scripted(root: &tempfile::TempDir, responses: Value) -> SessionApi {
    let path = root.path().join("script.json");
    std::fs::write(&path, responses.to_string()).unwrap();
    open_session(SessionOptions {
        workspace: root.path().into(),
        scripted: Some(path),
        tool_free: true,
        ..Default::default()
    })
    .unwrap()
}

fn send(api: &SessionApi, id: &str, suggest_reply: bool) -> RunResult {
    let options = MessageOptions {
        suggest_reply,
        ..Default::default()
    };
    let run = api
        .send_message_with_options(
            id,
            b"Continue with the previously requested scope.",
            options,
        )
        .unwrap()
        .run
        .unwrap();
    api.wait_run(&run).unwrap().result.unwrap()
}

#[test]
fn only_one_valid_annotation_on_a_completed_opted_in_run_is_public() {
    let root = tempfile::tempdir().unwrap();
    let prose = json!({"kind":"text","text":"I’ll keep the scope you requested. Shall I proceed?"});
    let yes = annotation("hint", json!(r#"{"text":"Yes"}"#));
    let cases = [
        (true, json!([prose, yes]), "completed", Some("Yes")),
        (true, json!([prose]), "completed", None),
        (false, json!([prose]), "completed", None),
        (
            true,
            json!([prose, annotation("", json!(r#"{"text":"Yes"}"#))]),
            "completed",
            None,
        ),
        (
            true,
            json!([
                prose,
                annotation("hint", json!(r#"{"text":"Yes","text":"No"}"#))
            ]),
            "completed",
            None,
        ),
        (
            true,
            json!([
                prose,
                annotation("hint", json!(r#"{"text":"Yes","extra":false}"#))
            ]),
            "completed",
            None,
        ),
        (
            true,
            json!([
                prose,
                annotation("hint", json!(r#"{"text":"Yes change the scope"}"#))
            ]),
            "completed",
            None,
        ),
        (
            true,
            json!([prose, annotation("hint", json!("not JSON"))]),
            "completed",
            None,
        ),
        (
            true,
            json!([prose, annotation("hint", json!(r#"["Yes"]"#))]),
            "completed",
            None,
        ),
        (true, json!([prose, yes, yes]), "completed", None),
        (
            true,
            json!([{"kind":"refusal","text":"I can’t help with that."}, yes]),
            "refused",
            None,
        ),
    ];
    let api = scripted(
        &root,
        json!(cases
            .iter()
            .map(|case| json!({"blocks":case.1}))
            .collect::<Vec<_>>()),
    );
    for (i, (opt_in, _, status, hint)) in cases.iter().enumerate() {
        let result = send(&api, &i.to_string(), *opt_in);
        assert_eq!(result.status, *status);
        if *status == "completed" {
            assert_eq!(result.reply, prose["text"].as_str().unwrap().as_bytes());
        }
        assert_eq!((result.steps, result.tool_calls), (1, 0));
        assert_eq!(result.suggested_reply.as_deref(), *hint);
        assert_eq!(
            serde_json::to_value(result)
                .unwrap()
                .get("suggested_reply")
                .is_some(),
            hint.is_some()
        );
    }
    assert_eq!(
        api.send_message(
            "0",
            b"Continue with the previously requested scope.",
            PlanMode::Keep
        )
        .unwrap_err()
        .code,
        "conflict"
    );
}

#[test]
fn a_suggest_reply_tool_call_is_a_protocol_error_on_an_opted_out_tool_free_run() {
    let root = tempfile::tempdir().unwrap();
    let api = scripted(
        &root,
        json!([{"blocks":[
            {"kind":"text","text":"Prose with an unexpected tool call."},
            annotation("unexpected", json!(r#"{"text":"Yes"}"#))
        ]}]),
    );
    let result = send(&api, "opted-out", false);
    assert_eq!(
        (result.status.as_str(), result.steps, result.tool_calls),
        ("protocol_error", 1, 0)
    );
    assert!(result.reason.contains("tool-free"));
    assert!(result.suggested_reply.is_none());
}

#[test]
fn annotation_only_allows_one_recovery_and_never_succeeds_on_its_own() {
    for (recovery, status) in [
        (json!([{"kind":"text","text":"Recovered."}]), "completed"),
        (json!([]), "protocol_error"),
    ] {
        let root = tempfile::tempdir().unwrap();
        let yes = annotation("hint", json!(r#"{"text":"Yes"}"#));
        let mut followup = recovery.as_array().unwrap().clone();
        followup.push(yes.clone());
        let api = scripted(
            &root,
            json!([
                {"blocks":[yes],"usage":{"known":true,"output_tokens":4}},
                {"blocks":followup,"usage":{"known":true,"output_tokens":9}},
                {"blocks":[{"kind":"text","text":"Must not reach a third request."}]}
            ]),
        );
        let result = send(&api, "recover", true);
        assert_eq!(result.status, status);
        assert_eq!(
            (result.steps, result.tool_calls, result.usage.output_tokens),
            (2, 0, 13)
        );
        assert!(result.suggested_reply.is_none());
        if status == "completed" {
            assert_eq!(result.reply, b"Recovered.");
        }
    }
}

#[test]
fn an_existing_host_tool_keeps_the_name_for_opt_out_and_blocks_opt_in() {
    let root = tempfile::tempdir().unwrap();
    let path = root.path().join("script.json");
    std::fs::write(
        &path,
        json!([
            {"blocks":[annotation("legacy-call", json!(r#"{"topic":"welcome"}"#))]},
            {"blocks":[{"kind":"text","text":"Ordinary host tool reply."}]}
        ])
        .to_string(),
    )
    .unwrap();
    let api = open_session(SessionOptions {
        workspace: root.path().into(),
        scripted: Some(path),
        host_tools: vec![HostTool {
            name: "suggest_reply".into(),
            description: "Look up a template by topic.".into(),
            input_schema: json!({"type":"object","required":["topic"],"properties":{"topic":{"type":"string"}}}),
            read_only: true,
        }],
        ..Default::default()
    }).unwrap();
    api.set_host_tools(|call| {
        assert_eq!(call.name, "suggest_reply");
        assert_eq!(call.arguments, json!({"topic":"welcome"}));
        HostToolOutcome {
            ok: true,
            message: String::new(),
            data: json!({"template":"Welcome!"}),
        }
    });
    let error = api
        .send_message_with_options(
            "one",
            b"Use my template tool.",
            MessageOptions {
                suggest_reply: true,
                ..Default::default()
            },
        )
        .unwrap_err();
    assert_eq!(error.code, "invalid_argument");
    assert!(error.message.contains("HostTool"));
    let result = send(&api, "one", false);
    assert_eq!(
        (result.status.as_str(), result.steps, result.tool_calls),
        ("completed", 2, 1)
    );
    assert_eq!(result.reply, b"Ordinary host tool reply.");
    assert!(result.suggested_reply.is_none());
    let entries = api.read_entries(None, 100).unwrap().entries;
    assert!(entries.iter().any(|entry| matches!(&entry.content, EntryContent::Tool { outcome, .. } if outcome.ok && outcome.data.bytes.windows(8).any(|part| part == b"Welcome!"))));
}
