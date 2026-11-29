use crate::provider::{array, raw_tokens};
use serde::Deserialize;
use serde_json::{json, Value};

/// Wire name reserved for an opted-in Run.
pub(crate) const NAME: &str = "suggest_reply";
/// Internal response field, removed before validation, tracing or committing an answer.
pub(crate) const ATTEMPT: &str = "suggest_reply_attempt";

/// A legacy declaration owns the name for the whole opening, even when temporarily withheld.
pub(crate) fn host_tool_declared(config: &Value) -> bool {
    array(config, "host_tools")
        .iter()
        .any(|tool| tool["name"] == NAME)
}

/// Advertise the optional annotation alongside (but not as part of) the dispatch surface.
pub(crate) fn wire_specs(request: &Value) -> impl Iterator<Item = &Value> {
    static SPEC: std::sync::LazyLock<Value> = std::sync::LazyLock::new(|| {
        json!({
                "name": NAME,
                "description": "Optional one-way annotation, never an action or consent. Write your normal complete reply first. Then, only if highly confident in the user's likely next reply, call this once with 1–3 plain words, at most 48 characters. 'Yes' can fit a faithful read-back of what the user already requested, with the same repository, model, effort, task and PR scope. Do not suggest agreement to a new or changed decision, scope or permission. Omit when uncertain or waiting on real tools; never put the hint in the prose or expect a result.",
                "input_schema": {"type":"object","properties":{"text":{"type":"string","maxLength":48}},"required":["text"],"additionalProperties":false}
        })
    });
    array(request, "tools")
        .iter()
        .chain((request[NAME] == true).then(|| &*SPEC))
}

/// Own the name on requests from opted-in Runs, including their no-offer recovery.
pub(crate) fn reserves_name(request: &Value) -> bool {
    request[NAME].is_boolean()
}

/// Strip unoffered candidates after removing their native calls on recovery.
pub(crate) fn drop_if_disabled(request: &Value, response: &mut Value) {
    if request[NAME] != true {
        if let Some(fields) = response.as_object_mut() {
            fields.shift_remove(ATTEMPT);
        }
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Arguments {
    text: String,
}

fn text(arguments: &[u8]) -> Option<String> {
    if arguments.trim_ascii_start().first() != Some(&b'{') {
        return None;
    }
    let Arguments { text } = serde_json::from_slice(arguments).ok()?;
    if text.chars().count() > 48 || text.split(' ').count() > 3 {
        return None;
    }
    let phrase = text.strip_suffix(['.', '?', '!']).unwrap_or(&text);
    phrase
        .split(' ')
        .all(|word| {
            word.starts_with(char::is_alphanumeric)
                && word.ends_with(char::is_alphanumeric)
                && word
                    .chars()
                    .all(|c| c.is_alphanumeric() || matches!(c, '\'' | '’' | '-'))
        })
        .then_some(text)
}

/// Candidate and presence for one provider attempt. Null means present but invalid or duplicate.
#[derive(Default)]
pub(crate) struct Attempt(Option<Value>);

impl Attempt {
    fn record(&mut self, candidate: Option<String>) {
        self.0 = Some(if self.0.is_none() {
            json!(candidate)
        } else {
            Value::Null
        });
    }

    /// Keep presence for annotation-only recovery, even when the hint itself cannot be used.
    pub(crate) fn insert(self, response: &mut Value) {
        if let Some(value) = self.0 {
            response[ATTEMPT] = value;
        }
    }

    /// Recognize before ordinary ToolCall validation, so malformed envelopes cannot poison prose.
    pub(crate) fn observe(&mut self, raw: &[u8], kind: &str, provider: &str) -> bool {
        let fields = raw_tokens::members(raw);
        let values = |name: &'static str| {
            fields
                .iter()
                .filter(move |(key, _)| key.eq_ignore_ascii_case(name))
                .map(|(_, value)| *value)
        };
        let last_string = |name| {
            values(name)
                .filter_map(|raw| serde_json::from_slice::<String>(raw).ok())
                .last()
        };
        if last_string("type").as_deref() != Some(kind)
            || last_string("name").as_deref() != Some(NAME)
        {
            return false;
        }
        let candidate = (|| {
            let one = |name| {
                let mut matches = values(name);
                let first = matches.next()?;
                matches.next().is_none().then_some(first)
            };
            let string = |name| serde_json::from_slice::<String>(one(name)?).ok();
            if string("type")? != kind || string("name")? != NAME {
                return None;
            }
            let id = if provider == "openai.responses" {
                "call_id"
            } else {
                "id"
            };
            if string(id)?.trim().is_empty() {
                return None;
            }
            let arguments = match provider {
                "openai.responses" => {
                    if values("status").next().is_some()
                        && string("status").as_deref() != Some("completed")
                    {
                        return None;
                    }
                    return text(string("arguments")?.as_bytes());
                }
                "anthropic.messages" => "input",
                _ => "arguments",
            };
            text(one(arguments)?)
        })();
        self.record(candidate);
        true
    }

    /// Reject a candidate without losing the marker needed for an annotation-only recovery.
    pub(crate) fn invalidate(&mut self) {
        if self.0.is_some() {
            self.0 = Some(Value::Null);
        }
    }

    /// Report whether any reserved call was present on this attempt.
    pub(crate) fn present(&self) -> bool {
        self.0.is_some()
    }
}

/// Scripted responses model normalized ToolCalls; strip their matching opaque replay too.
pub(crate) fn normalize_script(response: &mut Value) {
    let mut attempt = Attempt::default();
    if let Some(blocks) = response["blocks"].as_array_mut() {
        blocks.retain(|block| {
            let call = &block["call"];
            if block["kind"] != "tool_call" || call["name"] != NAME {
                return true;
            }
            attempt.record(
                call["call_id"]
                    .as_str()
                    .filter(|id| !id.trim().is_empty())
                    .and_then(|_| text(call["arguments"].as_str()?.as_bytes())),
            );
            false
        });
    }
    let native = &mut response["native"];
    let provider = native["provider"].as_str().unwrap_or_default().to_owned();
    let kind = if provider == "anthropic.messages" {
        "tool_use"
    } else {
        "function_call"
    };
    let mut replay = Attempt::default();
    if let Some(items) = native["items"].as_array_mut() {
        items.retain(|item| {
            !crate::raw::bytes(item).is_some_and(|raw| replay.observe(&raw, kind, &provider))
        });
    }
    if replay.present() && attempt.0 != replay.0 {
        attempt.0 = Some(Value::Null);
    }
    attempt.insert(response);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{anthropic, gemini, openai, types::json_bytes};

    #[test]
    fn wire_adapters_offer_only_on_opt_in_and_preserve_non_annotation_replay() {
        for provider in ["openai", "anthropic", "gemini"] {
            let (thought, prose, call, container, status, stop, args_key, id_key, result_type) =
                match provider {
                    "openai" => (
                        json!({"type":"reasoning","encrypted_content":"opaque"}),
                        json!({"type":"message","role":"assistant","content":[{"type":"output_text","text":"Plain reply."}]}),
                        "function_call",
                        "output",
                        "status",
                        "completed",
                        "arguments",
                        "call_id",
                        "function_call_output",
                    ),
                    "anthropic" => (
                        json!({"type":"thinking","thinking":"opaque","signature":"signed"}),
                        json!({"type":"text","text":"Plain reply."}),
                        "tool_use",
                        "content",
                        "stop_reason",
                        "tool_use",
                        "input",
                        "id",
                        "tool_result",
                    ),
                    _ => (
                        json!({"type":"thought","signature":"opaque"}),
                        json!({"type":"model_output","content":[{"type":"text","text":"Plain reply."}]}),
                        "function_call",
                        "steps",
                        "status",
                        "requires_action",
                        "arguments",
                        "id",
                        "function_result",
                    ),
                };
            let encode = |req: &Value| {
                match provider {
                    "openai" => openai::encode_request(req, false),
                    "anthropic" => anthropic::encode_request(req),
                    _ => gemini::encode_request(req),
                }
                .unwrap()
            };
            let normalize = |body: &Value| {
                let wire = json_bytes(body);
                match provider {
                    "openai" => openai::normalize_response(&wire, true),
                    "anthropic" => anthropic::normalize_response(&wire, true),
                    _ => gemini::normalize_response(&wire, true),
                }
                .unwrap()
            };
            let mut req = json!({"model":"unlisted-model","history":[{"kind":"user","user":{"text":"Continue?"}}]});
            assert!(array(&encode(&req), "tools").is_empty(), "{provider}");
            req[NAME] = json!(true);
            let body = encode(&req);
            let tool = &body["tools"][0];
            assert_eq!(tool["name"], NAME, "{provider}");
            let schema = if provider == "anthropic" {
                "input_schema"
            } else {
                "parameters"
            };
            assert_eq!(tool[schema]["additionalProperties"], false);
            assert_eq!(tool[schema]["required"], json!(["text"]));
            assert!(req.get("tools").is_none());

            let arguments = |args: Value| {
                if provider == "openai" {
                    json!(args.to_string())
                } else {
                    args
                }
            };
            let hint = json!({"type":call,"name":NAME,(id_key):"hint-id",(args_key):arguments(json!({"text":"Yes"}))});
            let mut malformed = hint.clone();
            malformed[id_key] = json!(5);
            malformed[args_key] = json!(false);
            for (annotations, expected) in [
                (vec![hint.clone()], json!("Yes")),
                (vec![malformed], Value::Null),
                (vec![hint.clone(), hint], Value::Null),
            ] {
                let mut items = vec![thought.clone(), prose.clone()];
                items.extend(annotations);
                let body = json!({(status):stop,(container):items});
                let mut resp = normalize(&body);
                assert_eq!(
                    resp.as_object_mut().unwrap().shift_remove(ATTEMPT),
                    Some(expected),
                    "{provider}"
                );
                assert_eq!(resp["blocks"].as_array().unwrap().len(), 1);
                let replay: Vec<_> = array(&resp["native"], "items")
                    .iter()
                    .map(|item| crate::raw::parse(item).unwrap())
                    .collect();
                assert_eq!(replay, [thought.clone(), prose.clone()]);
            }
            let real = json!({"type":call,"name":"read_file",(id_key):"real-id",(args_key):arguments(json!({"path":"fixture"}))});
            let mut resp = normalize(&json!({(status):stop,(container):[thought,real]}));
            assert!(resp
                .as_object_mut()
                .unwrap()
                .shift_remove(ATTEMPT)
                .is_none());
            req.as_object_mut().unwrap().shift_remove(NAME);
            req["history"].as_array_mut().unwrap().extend([
                json!({"kind":"assistant","assistant":resp}),
                json!({"kind":"tool","tool":{"call_id":"real-id","name":"read_file","outcome":{"ok":true}}}),
            ]);
            let wire = String::from_utf8(json_bytes(&encode(&req))).unwrap();
            for kept in ["opaque", "real-id", result_type] {
                assert!(wire.contains(kept), "{wire}");
            }
            assert!(!wire.contains(NAME), "{wire}");
        }
    }
}
