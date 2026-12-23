use crate::provider::{array, error, raw_tokens, s};
use crate::types::{json_string, usage_zero, ModelError};
use base64::{engine::general_purpose::STANDARD, Engine};
use serde_json::{json, Value};

fn mark(messages: &mut [Value]) {
    if let Some(last) = messages.last_mut() {
        if s(last, "role") == "user" {
            if let Some(block) = last["content"].as_array_mut().and_then(|a| a.last_mut()) {
                block["cache_control"] = json!({"type":"ephemeral"});
            }
        }
    }
}
fn flush(messages: &mut Vec<Value>, pending: &mut Vec<Value>) {
    if !pending.is_empty() {
        messages.push(json!({"role":"user","content":std::mem::take(pending)}));
    }
}

/// Images turns preview references into image blocks, or into text where pixels are missing.
fn images(references: Vec<Value>) -> Vec<Value> {
    references
        .iter()
        .map(|preview| match crate::image_context::pixels(preview) {
            Ok(bytes) => {
                json!({"type":"image","source":{"type":"base64","media_type":"image/png","data":STANDARD.encode(bytes)}})
            }
            Err(message) => {
                json!({"type":"text","text":crate::image_context::unavailable(preview, &message)})
            }
        })
        .collect()
}

/// Reports whether the output cap or the full context window cut the reply short.
fn cut_short(stop_reason: &str) -> bool {
    matches!(stop_reason, "max_tokens" | "model_context_window_exceeded")
}

// The API requires max_tokens, and every Claude 4 or later model accepts this much. It is not a
// claim about a model's limit, only what is sent when neither metadata nor documentation gives one.
const UNVERIFIED_MAX_TOKENS: i64 = 16_000;

/// max_tokens applies a request's lower output cap, if it has one, to the model's limit.
pub(crate) fn max_tokens(req: &Value, limit: i64) -> i64 {
    req["max_output_tokens"]
        .as_i64()
        .filter(|n| *n > 0)
        .map_or(limit, |n| n.min(limit))
}

pub fn encode_request(req: &Value) -> Result<Value, String> {
    let preview_count: usize = array(req, "history")
        .iter()
        .map(|entry| crate::image_context::entry_references(entry).len())
        .sum();
    if preview_count > crate::image_context::MAX_PREVIEWS {
        return Err(format!("request has {preview_count} active image previews, over the {} preview limit; retire older previews with context GC or start a new run", crate::image_context::MAX_PREVIEWS));
    }
    let mut messages = Vec::new();
    let mut pending = Vec::new();
    for (i, entry) in array(req, "history").iter().enumerate() {
        match s(entry, "kind") {
            "user" | "summary" | "shell" => {
                flush(&mut messages, &mut pending);
                let texts = crate::openai::entry_texts(entry)
                    .into_iter()
                    .map(|text| json!({"type":"text","text":text}));
                let pictures = images(crate::image_context::entry_references(entry));
                for block in texts.chain(pictures) {
                    if messages.last().is_some_and(|m| s(m, "role") == "user") {
                        messages.last_mut().unwrap()["content"]
                            .as_array_mut()
                            .unwrap()
                            .push(block);
                    } else {
                        messages.push(json!({"role":"user","content":[block]}));
                    }
                }
            }
            "assistant" => {
                flush(&mut messages, &mut pending);
                let native = &entry["assistant"]["native"];
                if s(native, "provider") != "anthropic.messages" {
                    return Err(format!("assistant turn carries {:?} items, which this adapter cannot continue from",s(native,"provider")));
                }
                if array(native, "items").is_empty() {
                    return Err("assistant turn carries no provider items to continue from".into());
                }
                messages.push(json!({"role":"assistant","content":native["items"]}));
            }
            "tool" => {
                let tool = &entry["tool"];
                let text = json_string(&tool["outcome"]);
                let pictures = images(crate::image_context::tool_references(tool));
                let content = if pictures.is_empty() {
                    json!(text)
                } else {
                    let mut blocks = vec![json!({"type":"text","text":text})];
                    blocks.extend(pictures);
                    json!(blocks)
                };
                let mut block =
                    json!({"type":"tool_result","tool_use_id":s(tool,"call_id"),"content":content});
                if !tool["outcome"]["ok"].as_bool().unwrap_or(false) {
                    block["is_error"] = json!(true);
                }
                pending.push(block);
            }
            _ => {}
        }
        if array(req, "cache_entries")
            .iter()
            .any(|n| n.as_u64() == Some((i + 1) as u64))
        {
            flush(&mut messages, &mut pending);
            mark(&mut messages);
        }
    }
    flush(&mut messages, &mut pending);
    if array(req, "cache_entries").len() < 3 {
        mark(&mut messages);
    }
    let limit =
        crate::catalog::anthropic_max_tokens(s(req, "model")).unwrap_or(UNVERIFIED_MAX_TOKENS);
    let max = max_tokens(req, limit);
    let mut body = json!({"model":s(req,"model"),"max_tokens":max,"system":[{"type":"text","text":s(req,"instructions"),"cache_control":{"type":"ephemeral"}}],"messages":if messages.is_empty(){Value::Null}else{json!(messages)}});
    if req["fast"] == true {
        body["speed"] = json!("fast");
    }
    let mut tools:Vec<Value>=crate::suggest_reply::wire_specs(req).map(|t|json!({"name":s(t,"name"),"description":s(t,"description"),"input_schema":t["input_schema"]})).collect();
    if req["web_search"] == true {
        tools.push(json!({"type":"web_search_20250305","name":"web_search","max_uses":8}));
    }
    if !tools.is_empty() {
        body["tools"] = json!(tools);
    }
    body["tool_choice"] = json!({"type":"auto","disable_parallel_tool_use":false});
    if !s(req, "reasoning_effort").is_empty() {
        body["output_config"] = json!({"effort":s(req,"reasoning_effort")});
    }
    if matches!(
        s(req, "model"),
        "claude-fable-5-2" | "claude-opus-5-6" | "claude-sonnet-5-6"
    ) {
        // These models reject replayed thinking if its conversation prefix changed.
        // GC, reply suggestions and summaries without hosted search can change it, so let
        // the server drop only mismatched blocks.
        body["thinking"] =
            json!({"type":"adaptive","block_binding":{"prefix_mismatch_behavior":"drop_block"}});
    }
    // GC invalidates Opus 5.5's conversation-bound thinking signatures. Other
    // models require a thinking mode with this option; keep their defaults.
    if s(req, "model") == "claude-opus-5-5"
        && array(req, "history").iter().any(|entry| {
            s(entry, "kind") == "tool" && s(&entry["tool"]["outcome"], "code") == "context_gc"
        })
    {
        body["thinking"] = json!({"block_binding":{"prefix_mismatch_behavior":"drop_block"}});
    }
    crate::openai::check_size(&body)?;
    Ok(body)
}

/// Normalize an ordinary Messages payload without reply annotations.
pub fn normalize(raw: &[u8]) -> Result<Value, ModelError> {
    normalize_response(raw, false)
}

/// Normalize using the request's wire-name ownership.
pub(crate) fn normalize_response(
    raw: &[u8],
    reserve_annotation: bool,
) -> Result<Value, ModelError> {
    let body = crate::provider::wire::decode(raw, &crate::provider::wire::ANTHROPIC_BODY).map_err(
        |_| {
            let mut error = error("protocol_error", "response is not valid JSON");
            if let Ok(body) = crate::provider::decode_json(raw) {
                error.usage = usage(&body);
            }
            error
        },
    )?;
    let usage = usage(&body);
    let fail = |status: &str, msg: String| ModelError {
        status: status.into(),
        message: msg,
        usage: usage.clone(),
    };
    let stop_reason = s(&body, "stop_reason");
    match stop_reason {
        "end_turn" | "tool_use" | "stop_sequence" | "refusal" | "pause_turn" => {}
        reason if cut_short(reason) => {
            return Err(fail(
                "incomplete_response",
                format!("provider returned an incomplete response: {reason}"),
            ))
        }
        "" => return Err(fail("protocol_error", "response has no stop_reason".into())),
        other => {
            return Err(fail(
                "protocol_error",
                format!("unsupported stop_reason {}", other),
            ))
        }
    }
    let raw_content = raw_tokens::array(raw_tokens::field(raw, "content").unwrap_or(b"[]"));
    let mut blocks = Vec::new();
    let mut previous_text = false;
    let mut searches = std::collections::BTreeMap::new();
    let mut native = Vec::new();
    let mut suggestion = crate::suggest_reply::Attempt::default();
    for raw_block in raw_content {
        if reserve_annotation && suggestion.observe(raw_block, "tool_use", "anthropic.messages") {
            previous_text = false;
            continue;
        }
        native.push(crate::raw::new(raw_block));
        let b = crate::provider::wire::decode(raw_block, &crate::provider::wire::ANTHROPIC_BLOCK)
            .map_err(|_| fail("protocol_error", "content block is not valid JSON".into()))?;
        let b = &b;
        let was_text = std::mem::replace(&mut previous_text, s(b, "type") == "text");
        match s(b, "type") {
            "text" => {
                let cited = array(b, "citations")
                    .iter()
                    .filter(|c| s(c, "type") == "web_search_result_location")
                    .map(|c| (s(c, "url"), s(c, "title")));
                // Citations split one paragraph into adjacent blocks; rejoin them as written.
                match blocks.last_mut() {
                    Some(last) if was_text => {
                        let text = format!("{}{}", s(last, "text"), s(b, "text"));
                        let earlier: Vec<Value> = array(last, "citations").to_vec();
                        let mut merged = crate::openai::text_block("text", &text);
                        merged = crate::openai::cite(
                            merged,
                            earlier
                                .iter()
                                .map(|c| (s(c, "url"), s(c, "title")))
                                .chain(cited),
                        );
                        *last = merged;
                    }
                    _ => blocks.push(crate::openai::cite(
                        crate::openai::text_block("text", s(b, "text")),
                        cited,
                    )),
                }
            }
            "thinking" | "redacted_thinking" => {}
            "server_tool_use" if s(b, "name") == "web_search" => {
                let id = s(b, "id");
                if id.is_empty() || searches.insert(id.to_owned(), Some(blocks.len())).is_some() {
                    return Err(fail(
                        "protocol_error",
                        "missing or duplicate web search id".into(),
                    ));
                }
                let input = raw_tokens::field(raw_block, "input")
                    .and_then(|raw| crate::provider::decode_json(raw).ok())
                    .unwrap_or(Value::Null);
                blocks.push(crate::openai::search_block(s(&input, "query")));
            }
            // Results follow their search; a failed search is data for the model, not a Run error.
            "web_search_tool_result" => {
                let index = searches
                    .get_mut(s(b, "tool_use_id"))
                    .and_then(Option::take)
                    .ok_or_else(|| {
                        fail(
                            "protocol_error",
                            "web search result without its search".into(),
                        )
                    })?;
                let search = &mut blocks[index];
                match &b["content"] {
                    Value::Array(results) => {
                        search["search"]["sources"] = json!(results
                            .iter()
                            .filter(|r| s(r, "type") == "web_search_result")
                            .map(|r| json!({"url":s(r,"url"),"title":s(r,"title")}))
                            .collect::<Vec<_>>())
                    }
                    other => {
                        let code = s(other, "error_code");
                        search["search"]["error"] =
                            json!(if code.is_empty() { "unavailable" } else { code });
                    }
                }
            }
            "tool_use" => {
                let arguments = raw_tokens::field(raw_block, "input")
                    .map(|raw| String::from_utf8_lossy(raw).into_owned())
                    .unwrap_or_default();
                blocks.push(json!({"kind":"tool_call","call":{"call_id":s(b,"id"),"name":s(b,"name"),"arguments":arguments}}));
            }
            other => {
                return Err(fail(
                    "protocol_error",
                    format!("unsupported content block type {}", other),
                ))
            }
        }
    }
    if stop_reason != "tool_use" {
        suggestion.invalidate();
    }
    if stop_reason == "pause_turn"
        && suggestion.present()
        && !blocks
            .iter()
            .any(|block| block["kind"] != "text" || !s(block, "text").trim().is_empty())
    {
        return Err(fail(
            "protocol_error",
            "paused response contains only a reply annotation".into(),
        ));
    }
    if stop_reason == "refusal" {
        let reason = s(&body["stop_details"], "explanation");
        blocks.push(crate::openai::text_block(
            "refusal",
            if reason.is_empty() {
                "the model declined this request"
            } else {
                reason
            },
        ));
    }
    let mut response = json!({});
    if !s(&body, "id").is_empty() {
        response["response_id"] = body["id"].clone();
    }
    if !s(&body, "model").is_empty() {
        response["model"] = body["model"].clone();
    }
    response["blocks"] = if blocks.is_empty() {
        Value::Null
    } else {
        json!(blocks)
    };
    response["native"] = json!({"provider":"anthropic.messages"});
    // The provider stopped a long search turn early; the loop continues it without new input.
    if stop_reason == "pause_turn" {
        response["paused"] = json!(true);
    }
    if !native.is_empty() {
        response["native"]["items"] = json!(native);
    }
    response["usage"] = usage;
    suggestion.insert(&mut response);
    Ok(response)
}

fn usage(body: &Value) -> Value {
    let u = &body["usage"];
    let mut usage = usage_zero(!u.is_null());
    usage["input_tokens"] = json!(u["input_tokens"]
        .as_i64()
        .unwrap_or(0)
        .wrapping_add(u["cache_creation_input_tokens"].as_i64().unwrap_or(0))
        .wrapping_add(u["cache_read_input_tokens"].as_i64().unwrap_or(0)));
    usage["cached_input_tokens"] = json!(u["cache_read_input_tokens"].as_i64().unwrap_or(0));
    usage["output_tokens"] = json!(u["output_tokens"].as_i64().unwrap_or(0));
    usage
}

/// Assemble validates a completed Messages stream before normalizing its reply.
/// Assemble an ordinary Messages stream without reply annotations.
pub fn assemble(raw: &[u8]) -> Result<Value, ModelError> {
    assemble_stream(raw, false)
}

/// Assemble a Messages stream using the request's wire-name ownership.
pub(crate) fn assemble_stream(raw: &[u8], reserve_annotation: bool) -> Result<Value, ModelError> {
    let mut message = Value::Null;
    let mut blocks = Vec::new();
    let mut arguments = std::collections::BTreeMap::<usize, String>::new();
    let mut stopped = false;
    let mut open = std::collections::BTreeSet::new();
    let malformed = || error("protocol_error", "invalid Messages stream event");
    let mut final_usage = false;
    let result = (|| {
        for data in crate::openai::stream_data(raw) {
            let event: Value = serde_json::from_slice(&data).map_err(|_| malformed())?;
            match s(&event, "type") {
                "message_start" => {
                    if !message.is_null() || !event["message"].is_object() {
                        return Err(malformed());
                    }
                    message = event["message"].clone();
                }
                "content_block_start" => {
                    let index = event["index"]
                        .as_u64()
                        .and_then(|index| usize::try_from(index).ok())
                        .ok_or_else(malformed)?;
                    if index != blocks.len() || !event["content_block"].is_object() {
                        return Err(malformed());
                    }
                    if !message.is_object() {
                        return Err(malformed());
                    }
                    open.insert(index);
                    blocks.push(event["content_block"].clone());
                }
                "content_block_delta" => {
                    let index = event["index"]
                        .as_u64()
                        .and_then(|index| usize::try_from(index).ok())
                        .ok_or_else(malformed)?;
                    let block = blocks.get_mut(index).ok_or_else(malformed)?;
                    if !open.contains(&index) {
                        return Err(malformed());
                    }
                    let delta = &event["delta"];
                    let field = match s(delta, "type") {
                        "text_delta" => "text",
                        "thinking_delta" => "thinking",
                        "signature_delta" => "signature",
                        "citations_delta" => {
                            if s(block, "type") != "text" || !delta["citation"].is_object() {
                                return Err(malformed());
                            }
                            if !block["citations"].is_array() {
                                block["citations"] = json!([]);
                            }
                            block["citations"]
                                .as_array_mut()
                                .unwrap()
                                .push(delta["citation"].clone());
                            continue;
                        }
                        "input_json_delta" => {
                            if !matches!(s(block, "type"), "tool_use" | "server_tool_use") {
                                return Err(malformed());
                            }
                            arguments
                                .entry(index)
                                .or_default()
                                .push_str(delta["partial_json"].as_str().ok_or_else(malformed)?);
                            continue;
                        }
                        _ => return Err(malformed()),
                    };
                    let expected = match field {
                        "text" => "text",
                        _ => "thinking",
                    };
                    if s(block, "type") != expected {
                        return Err(malformed());
                    }
                    if block[field].is_null() {
                        block[field] = json!("");
                    }
                    let Value::String(text) = &mut block[field] else {
                        return Err(malformed());
                    };
                    text.push_str(delta[field].as_str().ok_or_else(malformed)?);
                }
                "content_block_stop" => {
                    let index = event["index"]
                        .as_u64()
                        .and_then(|index| usize::try_from(index).ok())
                        .ok_or_else(malformed)?;
                    if !open.remove(&index) {
                        return Err(malformed());
                    }
                }
                "message_delta" => {
                    if !message.is_object() {
                        return Err(malformed());
                    }
                    for (key, value) in event["delta"].as_object().ok_or_else(malformed)? {
                        message[key] = value.clone();
                    }
                    if let Some(usage) = event["usage"].as_object() {
                        final_usage |= usage.get("output_tokens").and_then(Value::as_i64).is_some()
                            && !s(&message, "stop_reason").is_empty();
                        for (key, value) in usage {
                            if !message["usage"].is_object() {
                                message["usage"] = json!({});
                            }
                            message["usage"][key] = value.clone();
                        }
                    }
                }
                "message_stop" => {
                    stopped = true;
                    break;
                }
                "error" => {
                    return Err(error(
                        "provider_error",
                        &format!(
                            "provider reported a stream error: {}",
                            s(&event["error"], "message")
                        ),
                    ));
                }
                "ping" => {}
                _ => return Err(malformed()),
            }
        }
        let stop_reason = s(&message, "stop_reason");
        if cut_short(stop_reason) {
            return Err(error(
                "incomplete_response",
                &format!("provider returned an incomplete response: {stop_reason}"),
            ));
        }
        if !stopped || !message.is_object() || !open.is_empty() {
            return Err(error(
                "provider_error",
                "stream ended before the message completed",
            ));
        }
        for (index, input) in arguments {
            // A call without arguments may stream only empty text; its starting input stands.
            if input.trim().is_empty() {
                continue;
            }
            let block = &mut blocks[index];
            if crate::provider::decode_json(input.as_bytes()).is_ok() {
                block["input"] = crate::raw::new(input.as_bytes());
            } else if reserve_annotation
                && s(block, "type") == "tool_use"
                && s(block, "name") == crate::suggest_reply::NAME
            {
                block["input"] = Value::Null;
            } else {
                return Err(malformed());
            }
        }
        message["content"] = json!(blocks);
        Ok(())
    })();
    result.map_err(|mut error| {
        error.usage = usage(&message);
        error.usage["known"] =
            json!(final_usage && message["usage"]["input_tokens"].as_i64().is_some());
        error
    })?;
    Ok(message)
}

/// Transient classifies retryable Messages failures without accepting partial replies.
pub(crate) fn transient(raw: &[u8], reserve_annotation: bool) -> (String, Value) {
    let failure = match assemble_stream(raw, reserve_annotation) {
        Ok(body) => return (String::new(), usage(&body)),
        Err(failure) => failure,
    };
    if failure.status != "provider_error" {
        return (String::new(), failure.usage);
    }
    for data in crate::openai::stream_data(raw) {
        let Ok(event) = serde_json::from_slice::<Value>(&data) else {
            break;
        };
        if s(&event, "type") == "message_stop" || cut_short(s(&event["delta"], "stop_reason")) {
            return (String::new(), failure.usage);
        }
        if s(&event, "type") == "error" {
            if matches!(
                s(&event["error"], "type"),
                "overloaded_error" | "rate_limit_error" | "api_error"
            ) {
                return ("provider stream overload".into(), failure.usage);
            }
            break;
        }
    }
    (
        if failure.message == "stream ended before the message completed" {
            "stream ended early".into()
        } else {
            String::new()
        },
        failure.usage,
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn outgoing_max_tokens_is_the_models_limit_unless_the_request_asks_for_less() {
        let sent = |model: &str, requested: Value| {
            let config = json!({"provider":"anthropic"});
            let request = json!({"model":model,"max_output_tokens":requested,"history":[]});
            crate::provider::encode_request(&config, &request).unwrap()["max_tokens"].clone()
        };
        // A new Anthropic catalog row must state its documented limit here.
        let documented = [
            ("claude-haiku-5-5", 128_000),
            ("claude-sonnet-5-5", 128_000),
            ("claude-opus-5-5", 128_000),
            ("claude-fable-5-2", 128_000),
            ("claude-opus-5-6", 128_000),
            ("claude-sonnet-5-6", 128_000),
        ];
        let catalog = crate::catalog::models();
        let listed: Vec<_> = catalog
            .as_array()
            .unwrap()
            .iter()
            .filter(|info| info["provider"] == "anthropic")
            .map(|info| s(info, "id"))
            .collect();
        assert_eq!(listed, documented.map(|(model, _)| model));
        // Encoding is offline: other ids get their documented limit, never a sibling's.
        let unlisted = [
            ("claude-fable-5-1", 128_000),
            ("claude-opus-4-6", 128_000),
            ("claude-haiku-4-5", 64_000),
            ("claude-opus-4-5-20251101", 64_000),
            ("claude-future", 16_000),
            ("claude-opus-5-5-20260922", 16_000),
            ("", 16_000),
        ];
        for (model, limit) in documented.into_iter().chain(unlisted) {
            for unset in [Value::Null, json!(0), json!(-1)] {
                assert_eq!(sent(model, unset), limit, "{model}");
            }
            assert_eq!(sent(model, json!(8192)), 8192, "{model}");
            assert_eq!(sent(model, json!(limit)), limit, "{model}");
            assert_eq!(sent(model, json!(limit + 1)), limit, "{model}");
        }
    }
    #[test]
    fn a_full_context_window_is_an_incomplete_response_not_a_protocol_error() {
        let reason = "model_context_window_exceeded";
        let body = json!({"stop_reason":reason,"content":[{"type":"text","text":"partial"}],"usage":{"input_tokens":3,"output_tokens":9}});
        // The stream stops inside a tool call, so its arguments are not valid JSON.
        let stream = [
            json!({"type":"message_start","message":{"id":"m","model":"claude","content":[],"usage":{"input_tokens":3,"output_tokens":1}}}),
            json!({"type":"content_block_start","index":0,"content_block":{"type":"tool_use","id":"a","name":"read_file","input":{}}}),
            json!({"type":"content_block_delta","index":0,"delta":{"type":"input_json_delta","partial_json":"{\"path\":"}}),
            json!({"type":"content_block_stop","index":0}),
            json!({"type":"message_delta","delta":{"stop_reason":reason},"usage":{"output_tokens":9}}),
            json!({"type":"message_stop"}),
        ]
        .map(|event| format!("data: {event}\n\n"))
        .concat();
        for failure in [
            normalize(&crate::types::json_bytes(&body)).unwrap_err(),
            assemble(stream.as_bytes()).unwrap_err(),
        ] {
            assert_eq!(failure.status, "incomplete_response");
            assert!(failure.message.ends_with(reason), "{}", failure.message);
            assert_eq!(failure.usage["output_tokens"], 9);
        }
    }
    #[test]
    fn fast_requests_select_speed_without_changing_default_bytes() {
        let mut request = json!({"model":"claude-opus-5-5","instructions":"p","history":[]});
        let plain = encode_request(&request).unwrap();
        assert!(plain.get("speed").is_none());
        for fast in [json!(false), Value::Null, json!("true"), json!(1)] {
            request["fast"] = fast;
            assert_eq!(
                crate::types::json_bytes(&encode_request(&request).unwrap()),
                crate::types::json_bytes(&plain)
            );
        }
        request["fast"] = true.into();
        let mut body = encode_request(&request).unwrap();
        assert_eq!(body["speed"], "fast");
        assert!(body.get("service_tier").is_none());
        assert!(body.get("fast").is_none());
        body.as_object_mut().unwrap().shift_remove("speed");
        assert_eq!(
            crate::types::json_bytes(&body),
            crate::types::json_bytes(&plain)
        );
    }

    #[test]
    fn hosted_search_stream_keeps_results_for_continuation_and_rejoins_cited_text() {
        let result = json!({"type":"web_search_result","url":"https://a.example/x","title":"A","encrypted_content":"ENC","page_age":null});
        let citation = json!({"type":"web_search_result_location","url":"https://a.example/x","title":"A","encrypted_index":"IDX","cited_text":"x"});
        let events = [
            json!({"type":"message_start","message":{"id":"m","model":"claude","content":[],"usage":{"input_tokens":3,"output_tokens":1}}}),
            json!({"type":"content_block_start","index":0,"content_block":{"type":"server_tool_use","id":"srv","name":"web_search","input":{}}}),
            json!({"type":"content_block_delta","index":0,"delta":{"type":"input_json_delta","partial_json":"{\"query\":\"rust release\"}"}}),
            json!({"type":"content_block_stop","index":0}),
            json!({"type":"content_block_start","index":1,"content_block":{"type":"web_search_tool_result","tool_use_id":"srv","content":[result]}}),
            json!({"type":"content_block_stop","index":1}),
            json!({"type":"content_block_start","index":2,"content_block":{"type":"text","text":""}}),
            json!({"type":"content_block_delta","index":2,"delta":{"type":"text_delta","text":"It is "}}),
            json!({"type":"content_block_stop","index":2}),
            json!({"type":"content_block_start","index":3,"content_block":{"type":"text","text":"","citations":[]}}),
            json!({"type":"content_block_delta","index":3,"delta":{"type":"citations_delta","citation":citation}}),
            json!({"type":"content_block_delta","index":3,"delta":{"type":"text_delta","text":"1.100"}}),
            json!({"type":"content_block_stop","index":3}),
            json!({"type":"content_block_start","index":4,"content_block":{"type":"text","text":""}}),
            json!({"type":"content_block_delta","index":4,"delta":{"type":"text_delta","text":"."}}),
            json!({"type":"content_block_stop","index":4}),
            json!({"type":"message_delta","delta":{"stop_reason":"end_turn"},"usage":{"output_tokens":9,"server_tool_use":{"web_search_requests":1}}}),
            json!({"type":"message_stop"}),
        ];
        let raw = events
            .iter()
            .map(|event| format!("data: {event}\n\n"))
            .collect::<String>();
        let response = normalize(&crate::types::json_bytes(
            &assemble(raw.as_bytes()).unwrap(),
        ))
        .unwrap();
        assert_eq!(
            response["blocks"],
            json!([
                {"kind":"web_search","search":{"query":"rust release","sources":[{"url":"https://a.example/x","title":"A"}]}},
                {"kind":"text","text":"It is 1.100.","citations":[{"url":"https://a.example/x","title":"A"}]}
            ])
        );
        // The provider decrypts its own results and citation indexes on the next request.
        let request = encode_request(
            &json!({"model":"claude","history":[{"kind":"assistant","assistant":response}]}),
        )
        .unwrap();
        let native = crate::types::json_string(&request["messages"][0]["content"]);
        assert!(native.contains("\"encrypted_content\":\"ENC\""), "{native}");
        assert!(native.contains("\"encrypted_index\":\"IDX\""), "{native}");
        assert!(native.contains("\"query\":\"rust release\""), "{native}");
    }

    #[test]
    fn search_errors_are_data_and_pause_turn_is_accepted_as_paused() {
        let body = json!({"id":"m","model":"claude","stop_reason":"pause_turn","usage":{"input_tokens":1,"output_tokens":1},"content":[
            {"type":"server_tool_use","id":"srv","name":"web_search","input":{"query":"q"}},
            {"type":"web_search_tool_result","tool_use_id":"srv","content":{"type":"web_search_tool_result_error","error_code":"max_uses_exceeded"}}
        ]});
        let response = normalize(&crate::types::json_bytes(&body)).unwrap();
        assert_eq!(response["paused"], true);
        assert_eq!(
            response["blocks"][0]["search"]["error"],
            "max_uses_exceeded"
        );
        let orphan = json!({"id":"m","stop_reason":"end_turn","usage":{},"content":[
            {"type":"web_search_tool_result","tool_use_id":"srv","content":[]}
        ]});
        assert_eq!(
            normalize(&crate::types::json_bytes(&orphan))
                .unwrap_err()
                .status,
            "protocol_error"
        );
    }

    #[test]
    fn web_search_is_declared_only_when_requested() {
        let plain = encode_request(&json!({"model":"claude","history":[]})).unwrap();
        assert!(plain["tools"].is_null());
        let searching =
            encode_request(&json!({"model":"claude","history":[],"web_search":true})).unwrap();
        assert_eq!(
            searching["tools"],
            json!([{"type":"web_search_20250305","name":"web_search","max_uses":8}])
        );
    }

    #[test]
    fn completed_stream_preserves_thinking_tool_input_and_usage_for_continuation() {
        let events = [
            json!({"type":"message_start","message":{"id":"m","model":"claude","content":[],"usage":{"input_tokens":12,"output_tokens":1,"cache_read_input_tokens":4}}}),
            json!({"type":"content_block_start","index":0,"content_block":{"type":"thinking","thinking":"","signature":""}}),
            json!({"type":"content_block_delta","index":0,"delta":{"type":"thinking_delta","thinking":"private"}}),
            json!({"type":"content_block_delta","index":0,"delta":{"type":"signature_delta","signature":"signed"}}),
            json!({"type":"content_block_stop","index":0}),
            json!({"type":"content_block_start","index":1,"content_block":{"type":"text","text":""}}),
            json!({"type":"content_block_delta","index":1,"delta":{"type":"text_delta","text":"hello\nworld"}}),
            json!({"type":"content_block_stop","index":1}),
            json!({"type":"content_block_start","index":2,"content_block":{"type":"tool_use","id":"call","name":"read_file","input":{}}}),
            json!({"type":"content_block_delta","index":2,"delta":{"type":"input_json_delta","partial_json":"{\"path\":\"a\",\"n\":1.2300}"}}),
            json!({"type":"content_block_stop","index":2}),
            json!({"type":"message_delta","delta":{"stop_reason":"tool_use"},"usage":{"output_tokens":20}}),
            json!({"type":"message_stop"}),
        ];
        let raw = events
            .iter()
            .map(|event| format!("data: {event}\r\n\r\n"))
            .collect::<String>();
        let body = assemble(raw.as_bytes()).unwrap();
        let response = normalize(&crate::types::json_bytes(&body)).unwrap();
        assert_eq!(response["blocks"][0]["text"], "hello\nworld");
        assert_eq!(response["usage"]["output_tokens"], 20);
        assert_eq!(response["usage"]["input_tokens"], 16);
        let request = encode_request(
            &json!({"model":"claude","history":[{"kind":"assistant","assistant":response}]}),
        )
        .unwrap();
        let native = &request["messages"][0]["content"];
        assert!(crate::types::json_string(native).contains("signed"));
        let encoded = String::from_utf8(crate::types::json_bytes(native)).unwrap();
        assert!(encoded.contains("1.2300"), "{encoded}");
        let cutoff = raw.rfind("data:").unwrap();
        assert_eq!(
            assemble(&raw.as_bytes()[..cutoff]).unwrap_err().status,
            "provider_error"
        );
        let failed = raw[..cutoff].to_owned()
            + "data: {\"type\":\"error\",\"error\":{\"message\":\"overloaded\"}}\n\n";
        assert!(assemble(failed.as_bytes())
            .unwrap_err()
            .message
            .contains("overloaded"));
    }

    /// Assembles one completed turn whose tool calls start with `{}` and then stream these fragments.
    fn tool_call_turn(calls: &[&[&str]]) -> Result<Value, ModelError> {
        let mut events = vec![json!({"type":"message_start","message":{"id":"m","content":[]}})];
        for (index, fragments) in calls.iter().enumerate() {
            events.push(json!({"type":"content_block_start","index":index,"content_block":{"type":"tool_use","id":format!("call-{index}"),"name":"git_status","input":{}}}));
            for fragment in *fragments {
                events.push(json!({"type":"content_block_delta","index":index,"delta":{"type":"input_json_delta","partial_json":fragment}}));
            }
            events.push(json!({"type":"content_block_stop","index":index}));
        }
        events.push(json!({"type":"message_delta","delta":{"stop_reason":"tool_use"},"usage":{"output_tokens":2}}));
        events.push(json!({"type":"message_stop"}));
        let raw = events
            .iter()
            .map(|event| format!("data: {event}\n\n"))
            .collect::<String>();
        normalize(&crate::types::json_bytes(&assemble(raw.as_bytes())?))
    }

    #[test]
    fn a_tool_call_without_argument_text_keeps_its_starting_input() {
        for fragments in [&[""][..], &[" ", "\n\t", ""], &[]] {
            let response = tool_call_turn(&[fragments])
                .unwrap_or_else(|error| panic!("{fragments:?}: {}", error.message));
            assert_eq!(response["blocks"][0]["call"]["arguments"], "{}");
            // The next request replays the native item, so its input must stay an object too.
            let native = crate::types::json_string(&response["native"]["items"]);
            assert!(native.contains(r#""input":{}"#), "{native}");
        }
        for malformed in ["{", " {", "null}"] {
            let error = tool_call_turn(&[&[malformed]]).unwrap_err();
            assert_eq!(error.status, "protocol_error", "{malformed:?}");
        }
    }

    #[test]
    fn a_no_argument_call_and_the_call_after_it_keep_their_own_inputs() {
        let response = tool_call_turn(&[&[""], &["{\"path\":", "\"a\"}"]]).unwrap();
        let blocks = array(&response, "blocks");
        assert_eq!(blocks.len(), 2);
        for (index, arguments) in ["{}", r#"{"path":"a"}"#].into_iter().enumerate() {
            let call = &blocks[index]["call"];
            assert_eq!(call["call_id"], format!("call-{index}"));
            assert_eq!(call["arguments"], arguments);
        }
    }

    #[test]
    fn malformed_and_errored_streams_never_produce_an_accepted_message() {
        let start = json!({"type":"message_start","message":{"content":[]}});
        let block = json!({"type":"content_block_start","index":0,"content_block":{"type":"text","text":""}});
        let stop = json!({"type":"message_stop"});
        for (events, status) in [
            (vec![stop.clone()], "provider_error"),
            (vec![start.clone(), start.clone()], "protocol_error"),
            (vec![block.clone()], "protocol_error"),
            (
                vec![start.clone(), block.clone(), stop.clone()],
                "provider_error",
            ),
            (
                vec![
                    start.clone(),
                    json!({"type":"content_block_start","index":u64::MAX,"content_block":{"type":"text"}}),
                ],
                "protocol_error",
            ),
            (
                vec![
                    start.clone(),
                    block.clone(),
                    json!({"type":"content_block_delta","index":u64::MAX,"delta":{"type":"text_delta","text":"x"}}),
                ],
                "protocol_error",
            ),
            (
                vec![
                    start.clone(),
                    block.clone(),
                    json!({"type":"content_block_delta","index":0,"delta":{"type":"text_delta","text":42}}),
                ],
                "protocol_error",
            ),
            (
                vec![
                    start.clone(),
                    block.clone(),
                    json!({"type":"content_block_delta","index":0,"delta":{"type":"input_json_delta","partial_json":"{}"}}),
                ],
                "protocol_error",
            ),
            (
                vec![
                    start.clone(),
                    block.clone(),
                    json!({"type":"content_block_stop","index":0}),
                    json!({"type":"content_block_delta","index":0,"delta":{"type":"text_delta","text":"late"}}),
                ],
                "protocol_error",
            ),
            (
                vec![
                    start.clone(),
                    json!({"type":"content_block_start","index":0,"content_block":{"type":"tool_use","id":"c","name":"f","input":{}}}),
                    json!({"type":"content_block_delta","index":0,"delta":{"type":"input_json_delta","partial_json":"{"}}),
                    json!({"type":"content_block_stop","index":0}),
                    json!({"type":"message_delta","delta":{"stop_reason":"tool_use"},"usage":{"output_tokens":2}}),
                    stop.clone(),
                ],
                "protocol_error",
            ),
            (
                vec![
                    start.clone(),
                    block.clone(),
                    json!({"type":"content_block_delta","index":0,"delta":{"type":"text_delta","text":"speculative"}}),
                    json!({"type":"error","error":{"type":"overloaded_error","message":"overloaded"}}),
                ],
                "provider_error",
            ),
        ] {
            let raw = events
                .iter()
                .map(|event| format!("data: {event}\n\n"))
                .collect::<String>();
            assert_eq!(
                assemble(raw.as_bytes()).unwrap_err().status,
                status,
                "{raw}"
            );
        }
        assert_eq!(
            assemble(b"data: {invalid}\n\n").unwrap_err().status,
            "protocol_error"
        );
    }

    #[test]
    fn tool_results_precede_following_user_parts_and_keep_inherited_markers() {
        let native = crate::raw::new(
            br#"{ "type":"tool_use", "id":"call", "name":"echo", "input":{"n":1e+02,"n":2} }"#,
        );
        let user = json!({"text":"task","workspace":{"kind":"workspace_state"},"roster":{"kind":"agent_roster","threads":[]},"plan":"on"});
        let outcome = json!({"ok":false,"code":"failed","message":"failure","data":null,"truncated":false,"effect":"none"});
        let request = json!({"model":"m","cache_entries":[1,3],"history":[
            {"kind":"user","user":user},
            {"kind":"assistant","assistant":{"native":{"provider":"anthropic.messages","items":[native]}}},
            {"kind":"tool","tool":{"call_id":"call","outcome":outcome}},
            {"kind":"user","user":user}
        ]});
        let body = encode_request(&request).unwrap();
        let messages = body["messages"].as_array().unwrap();
        assert_eq!(messages.len(), 3);
        assert_eq!(messages[0]["content"].as_array().unwrap().len(), 4);
        assert_eq!(
            messages[0]["content"][3]["cache_control"]["type"],
            "ephemeral"
        );
        assert_eq!(
            crate::raw::bytes(&messages[1]["content"][0]),
            crate::raw::bytes(&native)
        );
        let content = messages[2]["content"].as_array().unwrap();
        assert_eq!(content.len(), 5);
        let expected = json!({"type":"tool_result","tool_use_id":"call","content":json_string(&outcome),"is_error":true,"cache_control":{"type":"ephemeral"}});
        assert_eq!(
            crate::types::json_bytes(&content[0]),
            crate::types::json_bytes(&expected)
        );
        for (block, text) in content[1..].iter().zip(crate::openai::entry_texts(
            &json!({"kind":"user","user":user}),
        )) {
            assert_eq!(block["type"], "text");
            assert_eq!(block["text"], text);
        }
        assert!(content[1]["cache_control"].is_null());
        assert!(content[2]["cache_control"].is_null());
        assert!(content[3]["cache_control"].is_null());
        assert_eq!(content[4]["cache_control"]["type"], "ephemeral");
        assert_eq!(request["history"][0]["user"], user);
    }
    #[test]
    fn gc_allows_prefix_bound_thinking_to_be_dropped_without_rewriting_history() {
        let response = normalize(br#"{"stop_reason":"tool_use","content":[{"type":"thinking","thinking":"private","signature":"bound"},{"type":"redacted_thinking","data":"opaque"},{"type":"tool_use","id":"a","name":"read_file","input":{}},{"type":"tool_use","id":"b","name":"read_file","input":{}}]}"#).unwrap();
        let later = normalize(br#"{"stop_reason":"end_turn","content":[{"type":"thinking","thinking":"later","signature":"later-bound"},{"type":"text","text":"done"}]}"#).unwrap();
        let accepted = vec![
            json!({"kind":"user","user":{"text":"task"}}),
            json!({"kind":"assistant","assistant":response}),
            json!({"kind":"tool","tool":{"call_id":"a","name":"read_file","outcome":{"ok":true,"code":"ok","data":{"text":"original"},"effect":"none"}}}),
            json!({"kind":"tool","tool":{"call_id":"b","name":"read_file","outcome":{"ok":true,"code":"ok","data":{"text":"current"},"effect":"none"}}}),
            json!({"kind":"assistant","assistant":later}),
            json!({"kind":"user","user":{"text":"continue"}}),
        ];
        let snapshot = accepted.clone();
        for gc in [false, true] {
            let dropped = if gc {
                json!({"a":{"placeholder":"[dropped: recall a]"}})
            } else {
                json!({})
            };
            let mut request = json!({"model":"claude-opus-5-5","history":crate::context_gc::history(&accepted, &dropped)});
            for followup in [false, true] {
                if followup {
                    request["history"].as_array_mut().unwrap().extend([
                        json!({"kind":"assistant","assistant":later}),
                        json!({"kind":"user","user":{"text":"continue"}}),
                    ]);
                }
                let body = encode_request(&request).unwrap();
                assert_eq!(body.get("thinking").is_some(), gc);
                if gc {
                    assert_eq!(
                        body["thinking"],
                        json!({"block_binding":{"prefix_mismatch_behavior":"drop_block"}})
                    );
                }
                assert_eq!(body["messages"][1]["content"], response["native"]["items"]);
                assert_eq!(body["messages"][3]["content"], later["native"]["items"]);
                for (i, id) in ["a", "b"].iter().enumerate() {
                    let result = &body["messages"][2]["content"][i];
                    assert_eq!(result["tool_use_id"], *id);
                    let outcome: Value = serde_json::from_str(s(result, "content")).unwrap();
                    assert_eq!(
                        outcome["code"],
                        if gc && i == 0 { "context_gc" } else { "ok" }
                    );
                }
            }
        }
        assert_eq!(accepted, snapshot);
    }

    #[test]
    fn claude_replays_thinking_verbatim_with_drop_block_on_strict_models() {
        let response = normalize(br#"{"stop_reason":"tool_use","content":[{"type":"thinking","thinking":"","signature":"bound"},{"type":"tool_use","id":"a","name":"read_file","input":{}}]}"#).unwrap();
        let accepted = vec![
            json!({"kind":"user","user":{"text":"task"}}),
            json!({"kind":"assistant","assistant":response}),
            json!({"kind":"tool","tool":{"call_id":"a","name":"read_file","outcome":{"ok":true,"code":"ok","data":{"text":"original"},"effect":"none"}}}),
        ];
        let collected =
            crate::context_gc::history(&accepted, &json!({"a":{"placeholder":"[dropped]"}}));
        let plain = json!({"model":"claude-fable-5-2","reasoning_effort":"max","history":accepted});
        // Each variant changes content before the stored thinking block, or could on a later request.
        let mut first = plain.clone();
        first["history"] = json!([accepted[0]]);
        let mut after_gc = plain.clone();
        after_gc["history"] = json!(collected);
        let mut suggestion = plain.clone();
        suggestion[crate::suggest_reply::NAME] = json!(true);
        let mut search = plain.clone();
        search["web_search"] = json!(true);
        for mut request in [first, plain, after_gc, suggestion, search] {
            for model in ["claude-fable-5-2", "claude-opus-5-6", "claude-sonnet-5-6"] {
                request["model"] = json!(model);
                let body = encode_request(&request).unwrap();
                assert_eq!(body["model"], model);
                assert_eq!(
                    body["thinking"],
                    json!({"type":"adaptive","block_binding":{"prefix_mismatch_behavior":"drop_block"}})
                );
                assert_eq!(body["output_config"], json!({"effort":"max"}));
                assert_eq!(body["tool_choice"]["type"], "auto");
                for rejected in ["temperature", "top_p", "top_k"] {
                    assert!(body.get(rejected).is_none());
                }
                if array(&request, "history").len() > 1 {
                    assert_eq!(body["messages"][1]["content"], response["native"]["items"]);
                }
            }
        }
    }

    #[test]
    fn gc_keeps_other_models_thinking_defaults_even_with_native_signatures() {
        let response = normalize(br#"{"stop_reason":"tool_use","content":[{"type":"thinking","thinking":"","signature":"opaque"},{"type":"tool_use","id":"a","name":"read_file","input":{}}]}"#).unwrap();
        let mut request = json!({"model":"claude-haiku-5-5","history":[
            {"kind":"user","user":{"text":"context_gc"}},
            {"kind":"assistant","assistant":response},
            {"kind":"tool","tool":{"call_id":"a","name":"read_file","outcome":{"ok":true,"code":"context_gc","message":"recall a","data":null,"effect":"none"}}}
        ]});
        for model in ["claude-haiku-5-5", "claude-sonnet-5-5", "unknown"] {
            request["model"] = json!(model);
            let body = encode_request(&request).unwrap();
            assert!(body.get("thinking").is_none());
        }
    }

    #[test]
    fn invalid_user_bytes_survive_text_block_and_cache_marker() {
        let text = crate::raw::string(b"raw\xff\xc0\x80\xef\xbf\xbd<&>\r");
        let request = json!({"model":"m","history":[{"kind":"user","user":{"text":text}}]});
        let body = encode_request(&request).unwrap();
        assert_eq!(body["messages"][0]["content"][0]["text"], text);
        assert_eq!(
            body["messages"][0]["content"][0]["cache_control"]["type"],
            "ephemeral"
        );
        let expected = "\"text\":\"raw\\ufffd\\ufffd\\ufffd�\\u003c\\u0026\\u003e\\r\"".as_bytes();
        let wire = crate::types::json_bytes(&body);
        assert!(wire
            .windows(expected.len())
            .any(|window| window == expected));
        assert!(!String::from_utf8(wire)
            .unwrap()
            .contains("__reagent_raw_string"));
    }
    #[test]
    fn usage_overflow_keeps_go_integer_wrapping_without_panicking() {
        let response = normalize(br#"{"stop_reason":"end_turn","content":[{"type":"text","text":"ok"}],"usage":{"input_tokens":9223372036854775807,"cache_creation_input_tokens":1}}"#).unwrap();
        assert_eq!(response["usage"]["input_tokens"], i64::MIN);
    }

    #[test]
    fn raw_arguments_and_usage() {
        let r=normalize(br#"{"stop_reason":"tool_use","content":[{"type":"tool_use","id":"x","name":"echo","input":{ "a" : 1 }}],"usage":{"input_tokens":3,"cache_read_input_tokens":7,"cache_creation_input_tokens":2,"output_tokens":1}}"#).unwrap();
        assert_eq!(r["blocks"][0]["call"]["arguments"], "{ \"a\" : 1 }");
        assert_eq!(r["usage"]["input_tokens"], 12);
    }
}
