use super::*;
use serde_json::json;
use std::{borrow::Cow, collections::BTreeMap, io::Write};

const INSTRUCTIONS: &str = "# Isolated BTW question\nAnswer only the next question from the captured historical context. Earlier workspace observations belong to their original entries; you have no current filesystem access. Tool declarations are retained only to reuse the historical prompt prefix: you cannot call tools, search, generate images, delegate, or continue the main task. Recorded calls already have outcomes and must not be executed again. Nothing you say is merged into the main conversation.\n";

/// Capture owns a bounded native request prefix and credential-free frozen bindings.
pub(super) struct Capture {
    config: Arc<Result<Value, ApiError>>,
    config_hash: [u8; 32],
    config_bytes: usize,
    projection_hash: [u8; 32],
    history: Result<Arc<str>, ApiError>,
    rate: f64,
    /// scripted shares immutable responses, never a mutable source cursor.
    pub scripted: Option<crate::provider::ScriptedCapture>,
    scripted_position: Option<usize>,
}

/// Source pairs an immutable capture with its main-owner publication identity.
#[derive(Clone)]
pub(super) struct Source {
    /// info identifies the boundary without exposing the private capture.
    pub info: BtwSource,
    /// capture identifies the exact immutable source used during two-phase admission.
    pub capture: Arc<Capture>,
    /// unpublished is cleared by the actual publication that installs this source.
    pub unpublished: bool,
}

struct Bounded {
    bytes: Vec<u8>,
    limit: usize,
}
impl Write for Bounded {
    fn write(&mut self, bytes: &[u8]) -> std::io::Result<usize> {
        let length = self.bytes.len().saturating_add(bytes.len());
        if length > self.limit {
            return Err(std::io::Error::other(
                "BTW capture exceeds the byte allowance",
            ));
        }
        if length > self.bytes.capacity() {
            let capacity = length
                .max(self.bytes.capacity().saturating_mul(2))
                .min(self.limit);
            self.bytes.reserve_exact(capacity - self.bytes.len());
        }
        self.bytes.extend_from_slice(bytes);
        Ok(bytes.len())
    }
    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}

fn history(session: &Session, limit: usize) -> Result<Arc<str>, ApiError> {
    // Validate the whole accepted graph, even when the request view hides older Entries.
    crate::chat::model_switch::visit_visible(&session.history, true, |_, _, _, _, _| {})
        .map_err(|reason| error("unsafe_context", &reason))?;
    let mut writer = Bounded {
        bytes: Vec::new(),
        limit,
    };
    let projected = session.state["handoff"].is_object()
        || (session.config["context_gc"] == true
            && session.state["gc_state"]["dropped"]
                .as_object()
                .is_some_and(|dropped| !dropped.is_empty()));
    let view = if projected {
        Cow::Owned(session.request_history())
    } else {
        Cow::Borrowed(session.history.as_slice())
    };
    serde_json::to_writer(&mut writer, &view).map_err(|_| {
        error(
            "context_too_large",
            "latest BTW source exceeds the captured byte allowance",
        )
    })?;
    Ok(String::from_utf8(writer.bytes)
        .expect("serialized history is UTF-8")
        .into())
}

/// prepare freezes the normal request view without granting the worker its source's tools.
pub(super) fn prepare(
    session: &Session,
    previous: Option<&Source>,
    history_changed: bool,
    generation: u64,
    run: Option<RunRef>,
    step: Option<u64>,
    published: ObservationStamp,
) -> Option<Source> {
    let request = crate::context::build_context(
        &session.config,
        crate::run_loop::scope("", "", 0),
        &[],
        session.tool_specs(),
    );
    let mut prefix = json!({"instructions":request["instructions"],"tools":request["tools"]});
    // Match the parent's next request, not an inherited fork's expired first-request markers.
    if session.config["agent_prefix"]["requested"] != true {
        prefix["cache_entries"] = request["cache_entries"].clone();
    }
    let mut bindings: BTreeMap<_, _> = [
        "provider",
        "model",
        "reasoning_effort",
        "fast",
        "auth_mode",
        "proxied",
        "model_retry_window",
        "workspace",
        "prompt",
        "context_window_tokens",
        "trace_dir",
        "in_memory",
    ]
    .into_iter()
    .filter_map(|key| session.config.get(key).map(|value| (key, value)))
    .collect();
    bindings.insert("agent_prefix", &prefix);
    let (config_bytes, config_hash) = observations::fingerprint(&bindings);
    let config_bytes = usize::try_from(config_bytes).unwrap_or(usize::MAX);
    let (_, projection_hash) = observations::fingerprint(&(
        &session.state["handoff"],
        &session.state["gc_state"]["dropped"],
    ));
    let history_changed = history_changed
        || previous.is_none_or(|old| old.capture.projection_hash != projection_hash);
    let rate = crate::run_loop::admission_rate(session);
    let scripted_position = session.provider.scripted_position();
    if !history_changed
        && previous.is_some_and(|old| {
            old.capture.config_hash == config_hash
                && old.capture.scripted_position == scripted_position
                && old.capture.rate == rate
        })
    {
        return None;
    }
    let config = previous
        .filter(|old| old.capture.config_hash == config_hash)
        .map(|old| old.capture.config.clone())
        .unwrap_or_else(|| {
            Arc::new({
                if config_bytes
                    > crate::openai::MAX_REQUEST_BYTES.saturating_sub(INSTRUCTIONS.len())
                {
                    Err(error(
                        "context_too_large",
                        "BTW frozen instructions exceed the byte allowance",
                    ))
                } else {
                    let mut config = json!(bindings);
                    config["tool_free"] = json!(true);
                    config["btw"] = json!(true);
                    config["max_steps"] = json!(1);
                    config["max_tool_calls"] = json!(0);
                    Ok(config)
                }
            })
        });
    let allowance = crate::openai::MAX_REQUEST_BYTES
        .saturating_sub(config_bytes)
        .saturating_sub(INSTRUCTIONS.len());
    let history = if !history_changed
        && previous.is_some_and(|old| {
            old.capture.config_bytes == config_bytes
                || old
                    .capture
                    .history
                    .as_ref()
                    .is_ok_and(|history| history.len() <= allowance)
        }) {
        previous.unwrap().capture.history.clone()
    } else {
        history(session, allowance)
    };
    Some(Source {
        info: BtwSource {
            session: published.event_cursor.session.clone(),
            published,
            history_generation: generation,
            entry_count: session.history.len() as u64,
            run,
            step,
            captured_at_ms: 0,
            pending_activity: None,
            model: session.config["model"].as_str().unwrap_or("").into(),
            reasoning_effort: session.config["reasoning_effort"]
                .as_str()
                .unwrap_or("")
                .into(),
        },
        unpublished: true,
        capture: Arc::new(Capture {
            config,
            config_hash,
            config_bytes,
            projection_hash,
            history,
            rate,
            scripted: session.provider.scripted_capture(),
            scripted_position,
        }),
    })
}

/// staged validates a complete question request without holding the shared State lock.
pub(super) fn staged(source: &Source, question: &[u8]) -> Result<(Value, Vec<Value>), ApiError> {
    let capture = &source.capture;
    let encoded = capture.history.as_ref().map_err(Clone::clone)?;
    let config = capture
        .config
        .as_ref()
        .as_ref()
        .map_err(Clone::clone)?
        .clone();
    let mut history: Vec<Value> = serde_json::from_str(encoded)
        .map_err(|reason| error("invalid_argument", &format!("decode BTW prefix: {reason}")))?;
    // Only the suffix changes; declarations on the wire never authorize tool dispatch.
    history.push(json!({"kind":"user","user":{"text":INSTRUCTIONS,"source":"btw_context"}}));
    let mut projected = history.clone();
    projected.push(json!({"kind":"user","user":{"text":crate::raw::string(question)}}));
    let request = crate::context::build_context(
        &config,
        crate::run_loop::scope("", "", 1),
        &projected,
        json!([]),
    );
    let size = if capture.scripted.is_some() {
        serde_json::to_vec(&request)
            .map_err(|e| error("invalid_argument", &e.to_string()))?
            .len()
    } else {
        let body = crate::provider::encode_request(&config, &request)
            .map_err(|reason| error("context_too_large", &reason))?;
        crate::types::json_bytes(&body).len()
    };
    if size > crate::openai::MAX_REQUEST_BYTES {
        return Err(error(
            "context_too_large",
            "BTW request exceeds the encoded byte limit",
        ));
    }
    let window = crate::catalog::effective_context_window(&config);
    if capture.scripted.is_none() && window == 0 {
        return Err(error(
            "context_too_large",
            "BTW source context window is unknown",
        ));
    }
    let tokens = if capture.scripted.is_some() {
        (size as f64 * capture.rate).ceil() as usize
    } else {
        crate::run_loop::admission_tokens(&config, &request, capture.rate)
            .map_err(|reason| error("context_too_large", &reason))?
    };
    if window > 0 && tokens.saturating_add(16_000) > window as usize {
        return Err(error(
            "context_too_large",
            "BTW request exceeds the estimated source model window allowance",
        ));
    }
    Ok((config, history))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn capture(session: &Session, previous: Option<&Source>) -> Option<Source> {
        prepare(
            session,
            previous,
            previous.is_none(),
            0,
            None,
            None,
            ObservationStamp {
                revision: 1,
                event_cursor: EventCursor {
                    session: SessionRef {
                        session_id: "source".into(),
                        instance_id: "opening".into(),
                    },
                    sequence: 0,
                },
                observed_at_ms: 0,
            },
        )
    }

    fn request(config: &Value, history: &[Value]) -> Value {
        crate::context::build_context(
            config,
            crate::run_loop::scope("", "", 1),
            history,
            crate::tools::specs(config),
        )
    }

    #[test]
    fn staged_provider_prefix_matches_normal_followup_and_keeps_opaque_bytes() {
        let root = tempfile::tempdir().unwrap();
        for (provider, model, native, item) in [
            (
                "openai",
                "gpt-6.1-sol",
                "openai.responses",
                br#"{ "type":"message", "role":"assistant", "content":[{"type":"output_text", "text":"answer\u0061"}] }"#.as_slice(),
            ),
            (
                "anthropic",
                "claude-opus-5-5",
                "anthropic.messages",
                br#"{ "type":"text", "text":"answer\u0061" }"#.as_slice(),
            ),
            (
                "gemini",
                "gemini-3-pro",
                "gemini.interactions",
                br#"{ "type":"model_output", "content":[{"type":"text", "text":"answer\u0061"}] }"#.as_slice(),
            ),
        ] {
            let mut session = Session::new(json!({"workspace":root.path(),"provider":provider,"model":model,"context_window_tokens":1_000_000,"prompt":{"text":"fixed instructions"}})).unwrap();
            session.history = vec![
                json!({"kind":"user","user":{"text":crate::raw::string(b"seed\xff"),"workspace":{"date":"2026-12-16"}}}),
                json!({"kind":"assistant","assistant":{"blocks":[{"kind":"text","text":"answer"}],"native":{"provider":native,"items":[crate::raw::new(item)]}}}),
            ];
            let source = capture(&session, None).unwrap();
            let (config, mut history) = staged(&source, b"question").unwrap();
            history.push(json!({"kind":"user","user":{"text":"question"}}));
            let mut normal = session.request_history();
            normal.push(json!({"kind":"user","user":{"text":"question"}}));
            let normal_request = request(&session.config, &normal);
            let btw_request = request(&config, &history);
            assert_eq!(config["tool_free"], true);
            assert_eq!(config["btw"], true);
            assert_eq!(
                crate::openai::cache_key(&btw_request),
                crate::openai::cache_key(&normal_request)
            );
            let mut btw = crate::provider::encode_request(&config, &btw_request).unwrap();
            let mut normal =
                crate::provider::encode_request(&session.config, &normal_request).unwrap();
            let field = if provider == "anthropic" {
                "messages"
            } else {
                "input"
            };
            let normal_len = normal[field].as_array().unwrap().len() - 1;
            normal[field].as_array_mut().unwrap().truncate(normal_len);
            btw[field].as_array_mut().unwrap().truncate(normal_len);
            let bytes = crate::types::json_bytes(&btw);
            assert_eq!(bytes, crate::types::json_bytes(&normal), "{provider}");
            let native_bytes = crate::raw::compact(item, true);
            assert!(bytes.windows(native_bytes.len()).any(|part| part == native_bytes));
        }
    }

    #[test]
    fn gc_and_handoff_changes_refresh_the_captured_request_view_without_a_history_rewrite() {
        let root = tempfile::tempdir().unwrap();
        let mut session = Session::new(json!({"workspace":root.path(),"provider":"openai","model":"gpt-6.1-sol","context_gc":true})).unwrap();
        session.history = vec![
            json!({"kind":"user","user":{"text":"seed"}}),
            json!({"kind":"assistant","assistant":{"blocks":[{"kind":"tool_call","call":{"call_id":"read","name":"read_file","arguments":"{}"}}],"native":{"provider":"openai.responses","items":[{"type":"function_call","call_id":"read","name":"read_file","arguments":"{}"}]}}}),
            json!({"kind":"tool","tool":{"call_id":"read","name":"read_file","outcome":{"ok":true,"code":"ok","data":"ORIGINAL_SENTINEL","effect":"none"}}}),
            json!({"kind":"assistant","assistant":{"blocks":[{"kind":"text","text":"answer"}],"native":{"provider":"openai.responses","items":[{"type":"message","role":"assistant","content":[{"type":"output_text","text":"answer"}]}]}}}),
        ];
        let first = capture(&session, None).unwrap();
        assert!(capture(&session, Some(&first)).is_none());
        session.state["gc_state"]["dropped"] = json!({"read":{"placeholder":"retired"}});
        let gc = capture(&session, Some(&first)).unwrap();
        let (_, history) = staged(&gc, b"question").unwrap();
        assert_eq!(&history[..session.history.len()], session.request_history());
        assert!(!serde_json::to_string(&history)
            .unwrap()
            .contains("ORIGINAL_SENTINEL"));
        session.state["handoff"] = json!({"text":"carried context","entries":4});
        let carried = capture(&session, Some(&gc)).unwrap();
        let (_, history) = staged(&carried, b"question").unwrap();
        assert_eq!(&history[..1], session.request_history());
        assert_eq!(history.len(), 2);
        assert_eq!(
            session.history[2]["tool"]["outcome"]["data"],
            "ORIGINAL_SENTINEL"
        );
    }

    #[test]
    fn native_images_and_reasoning_use_normal_window_allowances() {
        const CHILD: &str = "REAGENT_BTW_IMAGE_ADMISSION_TEST";
        let name = "session_api::btw_capture::tests::native_images_and_reasoning_use_normal_window_allowances";
        let root = tempfile::tempdir().unwrap();
        if std::env::var_os(CHILD).is_none() {
            let output = std::process::Command::new(std::env::current_exe().unwrap())
                .args(["--exact", name, "--nocapture"])
                .env_clear()
                .env("HOME", root.path())
                .env("XDG_CACHE_HOME", root.path().join("cache"))
                .env(CHILD, "1")
                .output()
                .unwrap();
            assert!(
                output.status.success(),
                "{}\n{}",
                String::from_utf8_lossy(&output.stdout),
                String::from_utf8_lossy(&output.stderr)
            );
            return;
        }
        let mut state = 1u32;
        let image = image::RgbImage::from_fn(448, 224, |_, _| {
            let mut pixel = [0u8; 3];
            for byte in &mut pixel {
                state ^= state << 13;
                state ^= state >> 17;
                state ^= state << 5;
                *byte = state as u8;
            }
            image::Rgb(pixel)
        });
        let mut png = std::io::Cursor::new(Vec::new());
        image::DynamicImage::ImageRgb8(image)
            .write_to(&mut png, image::ImageFormat::Png)
            .unwrap();
        let prepared = crate::images::prepare(png.get_ref()).unwrap();
        assert!(prepared.preview.len() > 300_000);
        let preview = crate::images::store(&prepared).unwrap();
        for images in [json!([]), json!([preview])] {
            let mut session = Session::new(json!({"workspace":root.path(),"provider":"openai","model":"gpt-6.1-sol","context_window_tokens":80_000})).unwrap();
            session.history = vec![
                json!({"kind":"user","user":{"text":"seed","images":images}}),
                json!({"kind":"assistant","assistant":{"blocks":[{"kind":"text","text":"answer"}],"native":{"provider":"openai.responses","items":[{"type":"reasoning","encrypted_content":"n".repeat(200_000)},{"type":"message","role":"assistant","content":[{"type":"output_text","text":"answer"}]}]}}}),
            ];
            let source = capture(&session, None).unwrap();
            let (config, mut history) = staged(&source, b"question").unwrap();
            history.push(json!({"kind":"user","user":{"text":"question"}}));
            let request = request(&config, &history);
            let body = crate::provider::encode_request(&config, &request).unwrap();
            assert!(crate::types::json_bytes(&body).len() / 2 + 16_000 > 80_000);
            assert!(
                crate::run_loop::admission_tokens(&config, &request, source.capture.rate).unwrap()
                    + 16_000
                    < 80_000
            );
        }
    }

    #[test]
    fn bounded_capture_counts_native_payloads_and_still_rejects_unsafe_graphs() {
        let root = tempfile::tempdir().unwrap();
        let mut session = Session::new(
            json!({"workspace":root.path(),"provider":"openai","model":"gpt-6.1-sol"}),
        )
        .unwrap();
        session.history = vec![
            json!({"kind":"assistant","assistant":{"blocks":[{"kind":"text","text":"visible"}],"native":{"provider":"openai.responses","items":[{"encrypted_content":"n".repeat(4096)}]}}}),
        ];
        assert_eq!(
            history(&session, 1024).unwrap_err().code,
            "context_too_large"
        );
        session.history.extend([
            json!({"kind":"assistant","assistant":{"blocks":[{"kind":"tool_call","call":{"call_id":"unknown","name":"write_file","arguments":"{}"}}]}}),
            json!({"kind":"tool","tool":{"call_id":"unknown","name":"write_file","outcome":{"effect":"unknown","code":"interrupted"}}}),
        ]);
        assert_eq!(history(&session, 1024).unwrap_err().code, "unsafe_context");
    }
}
