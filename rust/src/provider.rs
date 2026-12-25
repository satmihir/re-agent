use crate::types::{usage_add, usage_zero, ModelError};
use serde_json::{json, Value};
#[path = "provider/raw_tokens.rs"]
pub(crate) mod raw_tokens;
#[path = "provider/wire.rs"]
pub(crate) mod wire;
#[cfg(test)]
#[path = "provider/wire_tests.rs"]
mod wire_tests;

pub fn s<'a>(v: &'a Value, key: &str) -> &'a str {
    v.get(key).and_then(Value::as_str).unwrap_or("")
}
pub fn array<'a>(v: &'a Value, key: &str) -> &'a [Value] {
    v.get(key)
        .and_then(Value::as_array)
        .map(Vec::as_slice)
        .unwrap_or(&[])
}
pub fn error(status: &str, message: &str) -> ModelError {
    ModelError {
        status: status.into(),
        message: message.into(),
        usage: usage_zero(false),
    }
}

fn valid_http_endpoint(value: &str) -> bool {
    // WHATWG URL parsing repairs malformed URLs that Go's net/url rejects.
    if value.bytes().any(|byte| byte < 32 || byte == 127) {
        return false;
    }
    let Some(after_scheme) = value
        .strip_prefix("http://")
        .or_else(|| value.strip_prefix("https://"))
    else {
        return false;
    };
    if after_scheme.starts_with(['/', '?', '#']) || after_scheme.is_empty() {
        return false;
    }
    let bytes = value.as_bytes();
    for (index, byte) in bytes.iter().enumerate() {
        if *byte == b'%'
            && !(bytes.get(index + 1).is_some_and(u8::is_ascii_hexdigit)
                && bytes.get(index + 2).is_some_and(u8::is_ascii_hexdigit))
        {
            return false;
        }
    }
    reqwest::Url::parse(value)
        .ok()
        .is_some_and(|url| url.host_str().is_some_and(|host| !host.is_empty()))
}

pub fn validate_environment() -> Result<(), String> {
    for name in [
        "REAGENT_OPENAI_BASE_URL",
        "REAGENT_OPENAI_AUTH_ISSUER",
        "REAGENT_ANTHROPIC_BASE_URL",
        "REAGENT_GEMINI_BASE_URL",
    ] {
        let value = std::env::var(name).unwrap_or_default();
        if value.is_empty() {
            continue;
        }
        let valid = valid_http_endpoint(&value) && !value.contains(['?', '#']);
        if !valid {
            return Err(format!(
                "{} must be a full http or https URL with a host and no query or fragment",
                name
            ));
        }
    }
    for name in [
        "REAGENT_RESPONSE_HEADER_TIMEOUT",
        "REAGENT_RESPONSE_IDLE_TIMEOUT",
        "REAGENT_WORKSPACE_GIT_TIMEOUT",
        "REAGENT_KEY_COMMAND_TIMEOUT",
    ] {
        crate::transport::timeout(name, 1)?;
    }
    Ok(())
}

/// Selects OpenAI inference auth without requiring credentials for an unused route.
pub(crate) fn openai_auth_mode(config: &Value) -> Result<&'static str, String> {
    let mut choice = s(config, "openai_auth").to_owned();
    if choice.is_empty() {
        choice = std::env::var("REAGENT_OPENAI_AUTH").unwrap_or_default();
    }
    if choice.is_empty() {
        choice = "auto".into();
    }
    if !matches!(choice.as_str(), "auto" | "key" | "chatgpt") {
        return Err("--openai-auth must be auto, key or chatgpt".into());
    }
    let proxied = proxied("openai");
    if choice == "chatgpt" {
        if proxied {
            return Err("ChatGPT auth cannot be combined with API_PROXY_URL".into());
        }
        return Ok("chatgpt");
    }
    if proxied {
        return Ok("proxy");
    }
    if choice == "auto" && crate::auth::usable() {
        return Ok("chatgpt");
    }
    Ok("key")
}

/// Reports whether `provider`'s requests go to API_PROXY_URL instead of its own endpoint.
pub(crate) fn proxied(provider: &str) -> bool {
    !std::env::var("API_PROXY_URL")
        .unwrap_or_default()
        .is_empty()
        && std::env::var("API_PROXY_PROVIDER").unwrap_or_default() == provider
}

/// Names the one environment variable that authenticates `provider`, with its value; empty means none.
/// For a `_COMMAND` variable the value is the command that prints the credential.
pub(crate) fn credential(provider: &str) -> Result<(&'static str, String), String> {
    // ANTHROPIC_AUTH_TOKEN is the bearer credential many Anthropic-compatible gateways expect.
    let sources: &[&'static str] = match provider {
        "openai" => &["OPENAI_API_KEY", "REAGENT_OPENAI_API_KEY_COMMAND"],
        "gemini" => &["GEMINI_API_KEY", "REAGENT_GEMINI_API_KEY_COMMAND"],
        "anthropic" => &[
            "ANTHROPIC_API_KEY",
            "ANTHROPIC_AUTH_TOKEN",
            "REAGENT_ANTHROPIC_API_KEY_COMMAND",
            "REAGENT_ANTHROPIC_AUTH_TOKEN_COMMAND",
        ],
        _ => return Err("unsupported HTTP provider".into()),
    };
    let set: Vec<_> = sources
        .iter()
        .map(|name| (*name, std::env::var(name).unwrap_or_default()))
        .filter(|(_, value)| !value.is_empty())
        .collect();
    match set.as_slice() {
        [] => Ok((sources[0], String::new())),
        [one] => Ok(one.clone()),
        [first, second, ..] => Err(format!(
            "{} and {} are both set; unset one (an empty value counts as unset)",
            first.0, second.0
        )),
    }
}

/// Reports whether a credential for `provider` is present; a conflict counts, so it surfaces on selection.
pub(crate) fn has_credential(provider: &str) -> bool {
    match credential(provider) {
        Ok((_, value)) => !value.is_empty(),
        Err(_) => matches!(provider, "openai" | "anthropic" | "gemini"),
    }
}

/// Returns what a gateway at `provider`'s base URL expects before catalog model ids; empty means nothing.
pub(crate) fn model_prefix(provider: &str) -> String {
    std::env::var(match provider {
        "openai" => "REAGENT_OPENAI_MODEL_PREFIX",
        "anthropic" => "REAGENT_ANTHROPIC_MODEL_PREFIX",
        _ => return String::new(),
    })
    .unwrap_or_default()
}

// ChatGPT plan and API_PROXY_URL requests do not go to the base URL, so they keep catalog ids.
fn upstream_prefix(config: &Value) -> String {
    if config["proxied"] == true || s(config, "auth_mode") == "chatgpt" {
        return String::new();
    }
    model_prefix(s(config, "provider"))
}

/// Infers the provider from the supported model name prefixes.
pub(crate) fn infer_provider(model: &str) -> &'static str {
    if model.starts_with("claude-") {
        return "anthropic";
    }
    if model.starts_with("gemini-") {
        return "gemini";
    }
    "openai"
}

/// Rejects a legacy config that explicitly asks to enable removed model routing.
pub(crate) fn reject_auto(config: &Value) -> Result<(), String> {
    if config["auto"] == true {
        return Err(
            "Auto model routing was removed; select a model and reasoning effort manually".into(),
        );
    }
    Ok(())
}

/// Resolves the model, provider, and inference authentication for a Session.
pub fn configure(config: &mut Value) -> Result<(), String> {
    reject_auto(config)?;
    let scripted = !s(config, "scripted").is_empty();
    let mut model = s(config, "model").to_owned();
    if model.is_empty() {
        model = std::env::var("REAGENT_MODEL").unwrap_or_default();
    }
    let mut provider = s(config, "provider").to_owned();
    let inferred = infer_provider(&model);
    if provider.is_empty() {
        provider = inferred.into();
    } else if !matches!(
        provider.as_str(),
        "openai" | "anthropic" | "gemini" | "scripted"
    ) {
        return Err(format!(
            "unknown provider {:?}; use openai, anthropic or gemini",
            provider
        ));
    } else if !model.is_empty() && provider != inferred && provider != "scripted" {
        return Err(format!(
            "model {:?} selects the {} provider, but --provider {} was given",
            model, inferred, provider
        ));
    }
    if model.is_empty() {
        model = match provider.as_str() {
            "anthropic" => "claude-haiku-5-5",
            "gemini" => "gemini-4-hydrogen",
            _ => "gpt-6.2-sol",
        }
        .into();
    }
    let mut effort = s(config, "reasoning_effort").to_string();
    if effort == "auto" || config.get("reasoning_effort").is_none() {
        let info = crate::catalog::model_info(&model);
        effort = info
            .get("effort")
            .and_then(Value::as_str)
            .unwrap_or(if provider == "openai" { "low" } else { "" })
            .to_string();
    }
    if scripted {
        provider = "scripted".into();
        model = "scripted".into();
    }
    config["provider"] = json!(provider);
    config["model"] = json!(model);
    config["reasoning_effort"] = json!(effort);
    if provider == "gemini" {
        for option in ["web_search", "fast"] {
            if config[option] == true {
                return Err(format!("{option} is unavailable for Gemini"));
            }
        }
        let info = crate::catalog::model_info(&model);
        if !effort.is_empty()
            && (info.is_null() || crate::catalog::select_effort(&info, &effort).is_err())
        {
            return Err(format!(
                "unsupported Gemini reasoning effort {effort:?} for {model}"
            ));
        }
    }
    let endpoint = std::env::var("API_PROXY_URL").unwrap_or_default();
    let proxy_provider = std::env::var("API_PROXY_PROVIDER").unwrap_or_default();
    match (endpoint.is_empty(), proxy_provider.is_empty()) {
        (true, false) => return Err("API_PROXY_PROVIDER is set but API_PROXY_URL is not".into()),
        (false, true) => {
            return Err(
                "API_PROXY_URL is set but API_PROXY_PROVIDER is not; set it to openai or anthropic"
                    .into(),
            )
        }
        (false, false) => {
            if !matches!(proxy_provider.as_str(), "openai" | "anthropic") {
                return Err(format!(
                    "API_PROXY_PROVIDER {:?} is not supported; use openai or anthropic",
                    proxy_provider
                ));
            }
            if !valid_http_endpoint(&endpoint) {
                return Err("API_PROXY_URL must be a full http or https URL, such as http://localhost:8080/v1/responses or http://localhost:8080/v1/messages".into());
            }
        }
        _ => {}
    }
    let proxied = proxied(&provider);
    config["proxied"] = json!(proxied);
    let mode = if provider == "gemini" {
        "key"
    } else {
        openai_auth_mode(config)?
    };
    let preview = config["show_context"].as_bool().unwrap_or(false);
    if mode == "chatgpt" && !preview && !crate::auth::usable() {
        return Err("no usable ChatGPT plan login; run reagent login and grant plan usage, or use --openai-auth key".into());
    }
    config["auth_mode"] = json!(if scripted {
        ""
    } else if proxied {
        "proxy"
    } else if provider == "anthropic" {
        "key"
    } else {
        mode
    });
    if !scripted && !preview && !proxied && s(config, "auth_mode") != "chatgpt" {
        let (variable, value) = credential(&provider)?;
        if value.is_empty() {
            return Err(format!(
                "{} is not set{}; use --scripted or --show-context to work offline",
                if provider == "anthropic" {
                    "ANTHROPIC_API_KEY or ANTHROPIC_AUTH_TOKEN"
                } else {
                    variable
                },
                if provider == "openai" {
                    "; run reagent login to use your ChatGPT plan"
                } else {
                    ""
                }
            ));
        }
    }
    Ok(())
}

/// Reports whether the adapter encodes pixels for delivery, not whether the upstream accepts them.
pub(crate) fn delivers_image_pixels(config: &Value) -> bool {
    matches!(s(config, "provider"), "openai" | "anthropic")
}

/// Builds the streaming request body for the configured provider.
pub fn encode_request(config: &Value, request: &Value) -> Result<Value, String> {
    let mut body = if s(config, "provider") == "gemini" {
        crate::gemini::encode_request(request)?
    } else if s(config, "provider") == "anthropic" {
        crate::anthropic::encode_request(request)?
    } else {
        crate::openai::encode_live_request(
            request,
            config["proxied"].as_bool().unwrap_or(false) || s(config, "auth_mode") == "chatgpt",
        )?
    };
    body["stream"] = json!(true);
    // Only the wire name changes: cache keys, history and settings keep the catalog id.
    let prefix = upstream_prefix(config);
    if !prefix.is_empty() {
        body["model"] = json!(format!("{prefix}{}", s(&body, "model")));
    }
    crate::openai::check_size(&body)?;
    Ok(body)
}

/// ScriptedCapture owns immutable responses at one source cursor.
#[derive(Clone)]
pub(crate) struct ScriptedCapture {
    responses: std::sync::Arc<Vec<Value>>,
    next: usize,
}

/// Provider owns independent transport state and an optional immutable response script.
pub struct Provider {
    config: Value,
    responses: std::sync::Arc<Vec<Value>>,
    next: usize,
    transport: crate::transport::Transport,
}
impl Provider {
    pub fn new(config: &Value) -> Result<Self, String> {
        let mut responses = Vec::new();
        let path = s(config, "scripted");
        if !path.is_empty() {
            let raw = std::fs::read(path)
                .map_err(|e| format!("read script {}: {}", path, crate::errors::stable_io(&e)))?;
            let mut dec = serde_json::Deserializer::from_slice(&raw);
            let parse_error = |e| {
                format!(
                    "parse script {}: {}",
                    path,
                    crate::errors::json_error(&String::from_utf8_lossy(&raw), &e)
                )
            };
            let value =
                <Value as serde::Deserialize>::deserialize(&mut dec).map_err(parse_error)?;
            dec.end().map_err(parse_error)?;
            if !value.is_array() && !value.is_null() {
                return Err(format!(
                    "parse script {}: {}",
                    path,
                    crate::errors::field_error("value")
                ));
            }
            responses = value.as_array().cloned().unwrap_or_default();
            let original = raw_tokens::array(&raw);
            for (index, response) in responses.iter_mut().enumerate() {
                validate_script_response(response)
                    .map_err(|m| format!("parse script {}: {}", path, m))?;
                normalize_script(response);
                if let Some(items) = original
                    .get(index)
                    .and_then(|raw| raw_tokens::field(raw, "native"))
                    .and_then(|raw| raw_tokens::field(raw, "items"))
                {
                    if !array(&response["native"], "items").is_empty() {
                        response["native"]["items"] = json!(raw_tokens::array(items)
                            .into_iter()
                            .map(crate::raw::new)
                            .collect::<Vec<_>>());
                    }
                }
            }
            if responses.is_empty() {
                return Err(format!("script {} contains no responses", path));
            }
        }
        Ok(Self {
            config: config.clone(),
            responses: std::sync::Arc::new(responses),
            next: 0,
            transport: crate::transport::Transport::new(config),
        })
    }
    /// scripted_position identifies the loaded source cursor even after a rejected response.
    pub(crate) fn scripted_position(&self) -> Option<usize> {
        (self.name() == "scripted").then_some(self.next)
    }

    /// scripted_capture clones loaded responses without reading a file or moving the source cursor.
    pub(crate) fn scripted_capture(&self) -> Option<ScriptedCapture> {
        (self.name() == "scripted").then(|| ScriptedCapture {
            responses: self.responses.clone(),
            next: self.next,
        })
    }

    /// from_scripted_capture creates independent transport and cursor state from an immutable capture.
    pub(crate) fn from_scripted_capture(config: &Value, captured: ScriptedCapture) -> Self {
        Self {
            config: config.clone(),
            responses: captured.responses,
            next: captured.next,
            transport: crate::transport::Transport::new(config),
        }
    }

    pub fn name(&self) -> String {
        match s(&self.config, "provider") {
            "scripted" => "scripted",
            "anthropic" => "anthropic.messages",
            "gemini" => "gemini.interactions",
            _ => "openai.responses",
        }
        .into()
    }
    /// set_reply_preview publishes visible text of later model streams to a conversation Run's readers.
    pub(crate) fn set_reply_preview(
        &mut self,
        preview: Option<std::sync::Arc<crate::session_api::ReplyPreview>>,
    ) {
        self.transport.reply_preview = preview;
    }
    /// reply_preview returns the binding a replacement provider must keep within the same Run.
    pub(crate) fn reply_preview(&self) -> Option<std::sync::Arc<crate::session_api::ReplyPreview>> {
        self.transport.reply_preview.clone()
    }
    /// set_cancellation binds in-flight HTTP and retry waits to a run's cancellation token.
    pub fn set_cancellation(&mut self, token: std::sync::Arc<std::sync::atomic::AtomicBool>) {
        self.transport.cancellation = Some(token);
    }
    pub fn drain_events(&mut self) -> Vec<Value> {
        std::mem::take(&mut self.transport.events)
    }
    pub fn retry_usage(&self) -> Value {
        self.transport.retry_usage.clone()
    }
    pub fn generate(&mut self, request: &Value) -> Result<Value, ModelError> {
        self.generate_inner(request, None, None, None)
    }
    /// generate_traced records HTTP events synchronously through the borrowed recorder.
    pub fn generate_traced(
        &mut self,
        request: &Value,
        trace: &mut crate::trace::Trace,
    ) -> Result<Value, ModelError> {
        self.generate_inner(request, Some(trace), None, None)
    }
    /// generate_displayed records HTTP events and presents retries through the active region.
    pub fn generate_displayed(
        &mut self,
        request: &Value,
        trace: &mut crate::trace::Trace,
        region: Option<&crate::terminal::RegionHandle>,
    ) -> Result<Value, ModelError> {
        self.generate_inner(request, Some(trace), region, None)
    }
    /// generate_summary disables transient retries under the reserved two-minute deadline.
    pub fn generate_summary(
        &mut self,
        request: &Value,
        trace: &mut crate::trace::Trace,
        region: Option<&crate::terminal::RegionHandle>,
    ) -> Result<Value, ModelError> {
        self.generate_inner(
            request,
            Some(trace),
            region,
            Some(std::time::Instant::now() + std::time::Duration::from_secs(120)),
        )
    }
    fn generate_inner(
        &mut self,
        request: &Value,
        mut trace: Option<&mut crate::trace::Trace>,
        region: Option<&crate::terminal::RegionHandle>,
        summary_deadline: Option<std::time::Instant>,
    ) -> Result<Value, ModelError> {
        let reserve_annotation = crate::suggest_reply::reserves_name(request);
        if self.name() == "scripted" {
            if self.next >= self.responses.len() {
                return Err(error(
                    "protocol_error",
                    &format!("script exhausted after {} responses", self.responses.len()),
                ));
            }
            let mut result = self.responses[self.next].clone();
            self.next += 1;
            if reserve_annotation {
                crate::suggest_reply::normalize_script(&mut result);
                crate::suggest_reply::drop_if_disabled(request, &mut result);
            }
            return Ok(result);
        }
        let mut body = encode_request(&self.config, request).map_err(|m| {
            error(
                if m.starts_with("request is ") {
                    "limit_exceeded"
                } else {
                    "provider_error"
                },
                &m,
            )
        })?;
        self.transport.apply_model_limit(
            request,
            &mut body,
            trace.as_deref_mut(),
            summary_deadline,
        );
        // An isolated question accounts for every attempt itself; conversations use the Run's totals.
        let isolated = self.config["btw"] == true;
        let (status, raw) =
            match self
                .transport
                .call_generation(request, &body, trace, region, summary_deadline)
            {
                Ok(response) => response,
                Err(mut error) => {
                    if isolated {
                        // Transport errors inconsistently carry prior attempts; its accumulator is authoritative.
                        error.usage = self.transport.retry_usage.clone();
                        let missing = self
                            .transport
                            .sent_attempts
                            .saturating_sub(self.transport.reported_retries);
                        if missing > 0 {
                            error.usage["known"] = json!(false);
                            error.usage["unreported_attempts"] = json!(missing);
                        }
                    }
                    return Err(error);
                }
            };
        let mut result = if status != 200 {
            Err(crate::transport::provider_error(status, &raw))
        } else if s(&self.config, "provider") == "gemini" {
            if crate::openai::stream_shaped(&raw) {
                crate::gemini::assemble_stream(&raw, reserve_annotation).and_then(|body| {
                    crate::gemini::normalize_response(
                        &crate::types::json_bytes(&body),
                        reserve_annotation,
                    )
                })
            } else {
                crate::gemini::normalize_response(&raw, reserve_annotation)
            }
        } else if s(&self.config, "provider") == "anthropic" {
            if crate::openai::stream_shaped(&raw) {
                crate::anthropic::assemble_stream(&raw, reserve_annotation).and_then(|body| {
                    crate::anthropic::normalize_response(
                        &crate::types::json_bytes(&body),
                        reserve_annotation,
                    )
                })
            } else {
                crate::anthropic::normalize_response(&raw, reserve_annotation)
            }
        } else if body["stream"] == true && crate::openai::stream_shaped(&raw) {
            crate::openai::assemble(&raw).and_then(|body| {
                crate::openai::normalize_response(
                    &crate::types::json_bytes(&body),
                    reserve_annotation,
                )
            })
        } else {
            crate::openai::normalize_response(&raw, reserve_annotation)
        };
        if let Ok(response) = &mut result {
            crate::suggest_reply::drop_if_disabled(request, response);
            let prefix = upstream_prefix(&self.config);
            if let Some(id) = s(response, "model").strip_prefix(prefix.as_str()) {
                response["model"] = json!(id);
            }
        }
        if isolated {
            let usage = match &mut result {
                Ok(response) => &mut response["usage"],
                Err(error) => &mut error.usage,
            };
            let reported = u64::from(usage["known"] == true);
            let missing = self
                .transport
                .sent_attempts
                .saturating_sub(self.transport.reported_retries + reported);
            self.transport.retry_usage["unreported_attempts"] = json!(0);
            self.transport.retry_usage["known"] = json!(true);
            usage["unreported_attempts"] = json!(missing);
            if missing > 0 {
                usage["known"] = json!(false);
            }
        }
        result.map_err(|mut e| {
            usage_add(&mut e.usage, &self.transport.retry_usage);
            e
        })
    }
}
fn unknown(value: &Value, allowed: &[&str]) -> Result<(), String> {
    if let Some(obj) = value.as_object() {
        for key in obj.keys() {
            if !allowed.contains(&key.as_str()) {
                return Err(format!("unknown field {:?}", key));
            }
        }
    }
    Ok(())
}
fn validate_script_response(v: &Value) -> Result<(), String> {
    script_fields(
        v,
        &["response_id", "model"],
        &[],
        &["blocks"],
        &["native", "usage"],
    )?;
    script_fields(&v["native"], &["provider"], &[], &["items"], &[])?;
    script_fields(
        &v["usage"],
        &[],
        &[
            "input_tokens",
            "cached_input_tokens",
            "output_tokens",
            "reasoning_tokens",
            "unreported_attempts",
        ],
        &[],
        &[],
    )?;
    if !v["usage"]["known"].is_null() && !v["usage"]["known"].is_boolean() {
        return Err(crate::errors::field_error("usage.known"));
    }
    unknown(v, &["response_id", "model", "blocks", "native", "usage"])?;
    unknown(&v["native"], &["provider", "items"])?;
    unknown(
        &v["usage"],
        &[
            "known",
            "input_tokens",
            "cached_input_tokens",
            "output_tokens",
            "reasoning_tokens",
            "unreported_attempts",
        ],
    )?;
    for b in array(v, "blocks") {
        script_fields(b, &["kind", "text"], &[], &[], &["call"])?;
        script_fields(&b["call"], &["call_id", "name", "arguments"], &[], &[], &[])?;
        unknown(b, &["kind", "text", "call"])?;
        unknown(&b["call"], &["call_id", "name", "arguments"])?;
    }
    Ok(())
}
fn script_fields(
    v: &Value,
    strings: &[&str],
    ints: &[&str],
    arrays: &[&str],
    objects: &[&str],
) -> Result<(), String> {
    if !v.is_null() && !v.is_object() {
        return Err("invalid JSON value".into());
    }
    for (kind, keys) in [strings, ints, arrays, objects].iter().enumerate() {
        for key in *keys {
            if v[*key].is_null() {
                continue;
            }
            let valid = match kind {
                0 => v[*key].is_string(),
                1 => v[*key].as_i64().is_some(),
                2 => v[*key].is_array(),
                _ => v[*key].is_object(),
            };
            if !valid {
                return Err(crate::errors::field_error(key));
            }
        }
    }
    Ok(())
}
fn normalize_script(v: &mut Value) {
    if v.is_null() {
        *v = json!({});
    }
    if v.get("blocks").is_none() {
        v["blocks"] = Value::Null;
    }
    if v.get("native").is_none() || v["native"].is_null() {
        v["native"] = json!({});
    }
    let mut usage = usage_zero(false);
    if let Some(obj) = v["usage"].as_object() {
        for (k, val) in obj {
            usage[k] = val.clone();
        }
    }
    v["usage"] = usage;
    if let Some(blocks) = v["blocks"].as_array_mut() {
        for b in blocks {
            if b.get("kind").is_none() {
                b["kind"] = json!("");
            }
            if let Some(call) = b.get_mut("call") {
                if call.is_object() {
                    for k in ["call_id", "name", "arguments"] {
                        if call.get(k).is_none() {
                            call[k] = json!("");
                        }
                    }
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn gemini_selection_never_uses_openai_auth_or_deferred_capabilities() {
        let mut config =
            json!({"model":"gemini-4-hydrogen","show_context":true,"openai_auth":"chatgpt"});
        configure(&mut config).unwrap();
        assert_eq!(config["provider"], "gemini");
        assert_eq!(config["auth_mode"], "key");
        assert_eq!(config["reasoning_effort"], "high");
        assert_eq!(config["proxied"], false);
        assert_eq!(
            Provider::new(&config).unwrap().name(),
            "gemini.interactions"
        );
        for option in ["web_search", "fast"] {
            let mut invalid = config.clone();
            invalid[option] = json!(true);
            assert!(configure(&mut invalid).unwrap_err().contains(option));
        }
        config["reasoning_effort"] = json!("max");
        assert!(configure(&mut config).unwrap_err().contains("effort"));
        config["reasoning_effort"] = json!("high");
        config["provider"] = json!("openai");
        assert!(configure(&mut config)
            .unwrap_err()
            .contains("selects the gemini"));
    }

    #[test]
    fn endpoint_validation_rejects_url_parser_repairs() {
        for endpoint in [
            "http:opaque",
            "http:/missing",
            "http:///missing",
            "http://host/%zz",
            "http://u:%zz@host/",
            "http://host/\tpath",
            "http://host/\npath",
            "HTTP://host/",
        ] {
            assert!(!valid_http_endpoint(endpoint), "{endpoint:?}");
        }
        for endpoint in [
            "http://host",
            "https://u:p%40ss@host/a%20b",
            "http://[::1]:8080/path",
            "http://host/space in path",
        ] {
            assert!(valid_http_endpoint(endpoint), "{endpoint:?}");
        }
    }
    #[test]
    fn malformed_unicode_escape_is_an_error_not_a_panic() {
        for raw in [
            br#""\u""#.as_slice(),
            "\"\\u雪雪\"".as_bytes(),
            "\"\\ud800\\u雪雪\"".as_bytes(),
        ] {
            assert!(decode_json(raw).is_err());
        }
        assert_eq!(decode_json(br#""\ud800""#).unwrap(), json!("\u{fffd}"));
    }
    #[test]
    fn script_rejects_wrong_field_types() {
        for response in [
            json!({"blocks":1}),
            json!({"blocks":[{"call":{"arguments":{}}}]}),
            json!({"usage":{"known":"yes"}}),
            json!({"native":{"items":{}}}),
        ] {
            assert!(validate_script_response(&response).is_err());
        }
    }
    #[test]
    fn scripted_native_items_keep_original_token_bytes() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("script.json");
        let item = br#"{ "type":"reasoning", "n":1e+02, "n":"\u0061" }"#;
        let mut script = br#"[{"native":{"provider":"openai.responses","items":["#.to_vec();
        script.extend_from_slice(item);
        script.extend_from_slice(b"]}}]");
        std::fs::write(&path, script).unwrap();
        let mut provider = Provider::new(&json!({"provider":"scripted","scripted":path})).unwrap();
        let response = provider.generate(&json!({})).unwrap();
        assert_eq!(
            crate::raw::bytes(&response["native"]["items"][0]).unwrap(),
            item
        );
    }
    #[test]
    fn script_top_level_wrong_type_uses_the_declared_value_diagnostic() {
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("script.json");
        for script in [r#"{}"#, r#"true"#, r#"42"#, r#""text""#] {
            std::fs::write(&path, script).unwrap();
            let error = Provider::new(&json!({"provider":"scripted", "scripted":path}))
                .err()
                .unwrap();
            assert_eq!(error, format!("parse script {}: field \"value\" must be a value matching its declared JSON type", path.display()));
        }
    }
    #[test]
    fn script_exhaustion() {
        let d = tempfile::tempdir().unwrap();
        let path = d.path().join("s.json");
        std::fs::write(&path, r#"[{"blocks":[{"kind":"text","text":"ok"}]}]"#).unwrap();
        let mut p = Provider::new(&json!({"provider":"scripted","scripted":path})).unwrap();
        assert_eq!(p.generate(&json!({})).unwrap()["blocks"][0]["text"], "ok");
        assert_eq!(
            p.generate(&json!({})).unwrap_err().message,
            "script exhausted after 1 responses"
        );
    }
}

/// decode_json applies encoding/json's replacement of invalid UTF-8 and lone surrogates.
pub fn decode_json(raw: &[u8]) -> Result<Value, serde_json::Error> {
    let mut text = String::new();
    let mut rest = raw;
    while !rest.is_empty() {
        match std::str::from_utf8(rest) {
            Ok(valid) => {
                text.push_str(valid);
                break;
            }
            Err(e) => {
                let n = e.valid_up_to();
                text.push_str(std::str::from_utf8(&rest[..n]).unwrap());
                let bad = e.error_len().unwrap_or(rest.len() - n);
                for _ in 0..bad {
                    text.push('\u{fffd}');
                }
                rest = &rest[n + bad..];
            }
        }
    }
    let bytes = text.as_bytes();
    let mut fixed = String::new();
    let mut i = 0;
    let mut inside = false;
    while i < bytes.len() {
        if bytes[i] == b'"' {
            inside = !inside;
            fixed.push('"');
            i += 1;
            continue;
        }
        if inside && bytes[i] == b'\\' && i + 1 < bytes.len() {
            if bytes[i + 1] == b'u' && i + 6 <= bytes.len() {
                if let Some(n) = std::str::from_utf8(&bytes[i + 2..i + 6])
                    .ok()
                    .and_then(|s| u16::from_str_radix(s, 16).ok())
                {
                    if (0xd800..=0xdbff).contains(&n) {
                        let pair = if i + 12 <= bytes.len() && &bytes[i + 6..i + 8] == b"\\u" {
                            std::str::from_utf8(&bytes[i + 8..i + 12])
                                .ok()
                                .and_then(|s| u16::from_str_radix(s, 16).ok())
                                .is_some_and(|x| (0xdc00..=0xdfff).contains(&x))
                        } else {
                            false
                        };
                        if pair {
                            fixed.push_str(&text[i..i + 12]);
                            i += 12;
                            continue;
                        }
                        fixed.push_str("\\ufffd");
                        i += 6;
                        continue;
                    }
                    if (0xdc00..=0xdfff).contains(&n) {
                        fixed.push_str("\\ufffd");
                        i += 6;
                        continue;
                    }
                }
            }
            fixed.push('\\');
            i += 1;
            let ch = text[i..].chars().next().unwrap();
            fixed.push(ch);
            i += ch.len_utf8();
            continue;
        }
        let ch = text[i..].chars().next().unwrap();
        fixed.push(ch);
        i += ch.len_utf8();
    }
    serde_json::from_str(&fixed)
}

pub fn wire_fields(
    v: &Value,
    strings: &[&str],
    ints: &[&str],
    arrays: &[&str],
    objects: &[&str],
) -> bool {
    if !v.is_object() && !v.is_null() {
        return false;
    }
    strings.iter().all(|k| v[*k].is_null() || v[*k].is_string())
        && ints
            .iter()
            .all(|k| v[*k].is_null() || v[*k].as_i64().is_some())
        && arrays.iter().all(|k| v[*k].is_null() || v[*k].is_array())
        && objects.iter().all(|k| v[*k].is_null() || v[*k].is_object())
}
