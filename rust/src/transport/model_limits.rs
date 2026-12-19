//! Output limits of Claude models the catalog does not list, read from the endpoint's Models API.
use super::*;
use std::sync::Mutex;

const REFRESH: Duration = Duration::from_secs(60 * 60);
const RETRY: Duration = Duration::from_secs(60);
const LOOKUP_TIMEOUT: Duration = Duration::from_secs(5);
const MAX_BYTES: u64 = 1024 * 1024;

/// Entry is the last limit an endpoint reported for one model under one credential.
struct Entry {
    url: String,
    // For a credential command this is its text, so a rotated token keeps the entry.
    credential: String,
    limit: Option<i64>,
    refresh_at: Instant,
}

// One cache per process, so agents and served Sessions share what an endpoint reported.
static CACHE: Mutex<Vec<Entry>> = Mutex::new(Vec::new());

fn model_url(wire_model: &str) -> Option<String> {
    let base = base("REAGENT_ANTHROPIC_BASE_URL", ANTHROPIC_BASE);
    let mut url = reqwest::Url::parse(&format!("{base}/models")).ok()?;
    url.path_segments_mut().ok()?.push(wire_model);
    Some(url.into())
}

impl Transport {
    /// apply_model_limit replaces an uncatalogued Claude model's fallback max_tokens with its endpoint's limit.
    pub(crate) fn apply_model_limit(
        &mut self,
        request: &Value,
        body: &mut Value,
        mut trace: Option<&mut crate::trace::Trace>,
        deadline: Option<Instant>,
    ) {
        // A proxy stands in for one endpoint only, so there is no models API to ask.
        if s(&self.config, "provider") != "anthropic"
            || self.config["proxied"] == true
            || !crate::catalog::model_info(s(request, "model")).is_null()
        {
            return;
        }
        if let Some(limit) = self.model_limit(request, s(body, "model"), &mut trace, deadline) {
            body["max_tokens"] = json!(crate::anthropic::max_tokens(request, limit));
        }
    }

    fn model_limit(
        &mut self,
        request: &Value,
        wire_model: &str,
        trace: &mut Option<&mut crate::trace::Trace>,
        deadline: Option<Instant>,
    ) -> Option<i64> {
        // A credential problem is reported by the model request itself.
        let (variable, credential) = crate::provider::credential("anthropic").ok()?;
        let url = model_url(wire_model)?;
        let known = CACHE
            .lock()
            .unwrap()
            .iter()
            .find(|entry| entry.url == url && entry.credential == credential)
            .map(|entry| (entry.limit, entry.refresh_at));
        if let Some((limit, refresh_at)) = known {
            if Instant::now() < refresh_at {
                return limit;
            }
        }
        let cancellation = self.cancellation.clone();
        let token = |rejected: &str| {
            if !variable.ends_with("_COMMAND") {
                return Some(credential.clone());
            }
            let cancellation = cancellation.as_deref();
            crate::credential_command::token(
                variable,
                &credential,
                rejected,
                cancellation,
                deadline,
            )
            .ok()
        };
        let first = token("")?;
        let (mut status, mut reported) = self.read_model_limit(&url, variable, &first, deadline);
        // As for model requests, a 401 means a command's token expired: fetch a new one once.
        if status == 401 && variable.ends_with("_COMMAND") {
            (status, reported) = self.read_model_limit(&url, variable, &token(&first)?, deadline);
        }
        let last = known.and_then(|(limit, _)| limit);
        if self.request_cancelled(deadline) {
            return last;
        }
        let step = request["scope"]["step"].as_u64().unwrap_or(1) as usize;
        self.event(
            trace,
            "api.model_limit",
            step,
            json!({"model":wire_model,"http_status":status,"max_tokens":reported}),
        );
        let limit = reported.or(last);
        let wait = if reported.is_some() { REFRESH } else { RETRY };
        let mut cache = CACHE.lock().unwrap();
        cache.retain(|entry| entry.url != url || entry.credential != credential);
        cache.push(Entry {
            url,
            credential,
            limit,
            refresh_at: Instant::now() + wait,
        });
        limit
    }

    /// Returns the HTTP status, or 0 without a response, and the limit when the endpoint stated one.
    fn read_model_limit(
        &mut self,
        url: &str,
        variable: &str,
        token: &str,
        deadline: Option<Instant>,
    ) -> (u16, Option<i64>) {
        if self.client.is_none() {
            self.client = client().ok();
        }
        let Some(mut client) = self.client.clone() else {
            return (0, None);
        };
        let end = Instant::now() + LOOKUP_TIMEOUT;
        client.cancellation = self.cancellation.clone();
        client.deadline = Some(deadline.map_or(end, |deadline| deadline.min(end)));
        let bearer = variable.contains("AUTH_TOKEN");
        let Ok(response) = anthropic_headers(client.get(url), bearer, token).send() else {
            return (0, None);
        };
        let status = response.status().as_u16();
        let mut raw = Vec::new();
        if status != 200 || response.take(MAX_BYTES).read_to_end(&mut raw).is_err() {
            return (status, None);
        }
        let limit = crate::provider::decode_json(&raw)
            .ok()
            .and_then(|info| info["max_tokens"].as_i64())
            .filter(|limit| *limit > 0);
        (status, limit)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{
        io::Write,
        net::TcpListener,
        sync::{Arc, Mutex},
    };

    const KEY: &str = "fixture-anthropic-key";
    const CHILD: &str = "REAGENT_MODEL_LIMIT_TEST";

    /// Endpoint answers metadata reads from `models` in order and every Messages request with `reply`.
    struct Endpoint {
        url: String,
        lookups: Arc<Mutex<Vec<String>>>,
    }
    fn endpoint(models: &[(u16, &str)], reply: (u16, &str)) -> Endpoint {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let url = format!("http://{}/v1", listener.local_addr().unwrap());
        let lookups = Arc::new(Mutex::new(Vec::new()));
        let seen = lookups.clone();
        let own = |(status, body): (u16, &str)| (status, body.to_owned());
        let mut models = models
            .iter()
            .copied()
            .map(own)
            .collect::<Vec<_>>()
            .into_iter();
        let reply = own(reply);
        std::thread::spawn(move || {
            for stream in listener.incoming() {
                let mut stream = stream.unwrap();
                let headers = http::tests::request(&mut stream);
                let (status, body) = if headers.starts_with("get ") {
                    seen.lock().unwrap().push(headers);
                    models
                        .next()
                        .unwrap_or((500, "unexpected lookup".to_owned()))
                } else {
                    assert!(headers.starts_with("post /v1/messages "), "{headers}");
                    reply.clone()
                };
                write!(stream, "HTTP/1.1 {status} Fixture\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}", body.len()).unwrap();
            }
        });
        Endpoint { url, lookups }
    }
    impl Endpoint {
        fn lookups(&self) -> usize {
            self.lookups.lock().unwrap().len()
        }
    }

    const REPLY: (u16, &str) = (
        200,
        r#"{"id":"m","stop_reason":"end_turn","content":[{"type":"text","text":"ok"}],"usage":{"input_tokens":1,"output_tokens":1}}"#,
    );

    /// Sends one message through a new provider, as a new Session would, and returns the outgoing max_tokens.
    fn sent(endpoint: &Endpoint, model: &str, requested: Value) -> i64 {
        std::env::set_var("REAGENT_ANTHROPIC_BASE_URL", &endpoint.url);
        let config = json!({"provider":"anthropic","model":model});
        let mut provider = crate::provider::Provider::new(&config).unwrap();
        provider
            .generate(&json!({"model":model,"history":[],"max_output_tokens":requested}))
            .unwrap();
        let events = provider.drain_events();
        assert!(!json_string(&json!(events)).contains(KEY));
        let started = events
            .iter()
            .find(|event| event["event"] == "api.attempt.started")
            .unwrap();
        let body: Value =
            serde_json::from_str(started["data"]["request_body"].as_str().unwrap()).unwrap();
        body["max_tokens"].as_i64().unwrap()
    }
    fn expire() {
        for entry in CACHE.lock().unwrap().iter_mut() {
            entry.refresh_at = Instant::now();
        }
    }

    /// Runs the named test again in a child process, which owns its environment and cache.
    fn in_child(name: &str) -> bool {
        if std::env::var_os(CHILD).is_some() {
            return true;
        }
        let output = std::process::Command::new(std::env::current_exe().unwrap())
            .args([
                "--exact",
                &format!("transport::model_limits::tests::{name}"),
            ])
            .env_clear()
            .env(CHILD, "1")
            .env("PATH", "/usr/bin:/bin")
            .env("ANTHROPIC_API_KEY", KEY)
            .output()
            .unwrap();
        let stdout = String::from_utf8_lossy(&output.stdout);
        assert!(
            output.status.success() && stdout.contains("1 passed"),
            "{stdout}{}",
            String::from_utf8_lossy(&output.stderr)
        );
        false
    }

    #[test]
    fn unlisted_models_send_the_limit_their_endpoint_reports_after_one_lookup() {
        if !in_child("unlisted_models_send_the_limit_their_endpoint_reports_after_one_lookup") {
            return;
        }
        for (model, reported) in [
            ("claude-haiku-4-5-20251001", 64_000),
            ("claude-opus-4-1", 32_000),
            ("claude-future-9", 300_000),
            // A cap below the summary request still wins over that request.
            ("claude-small", 4_096),
        ] {
            let info = json!({"id":model,"max_tokens":reported}).to_string();
            let endpoint = endpoint(&[(200, &info)], REPLY);
            for (requested, expected) in [
                (Value::Null, reported),
                (json!(8192), reported.min(8192)),
                (json!(reported + 1), reported),
                (Value::Null, reported),
            ] {
                assert_eq!(sent(&endpoint, model, requested), expected, "{model}");
            }
            let lookups = endpoint.lookups.lock().unwrap();
            assert_eq!(lookups.len(), 1, "{model}");
            assert!(lookups[0].starts_with(&format!("get /v1/models/{model} ")));
            assert!(lookups[0].contains(&format!("x-api-key: {KEY}\r\n")));
            assert!(lookups[0].contains("anthropic-version: 2023-06-01\r\n"));
        }
    }

    #[test]
    fn catalog_models_send_their_documented_limit_without_a_lookup() {
        if !in_child("catalog_models_send_their_documented_limit_without_a_lookup") {
            return;
        }
        let endpoint = endpoint(&[], REPLY);
        assert_eq!(sent(&endpoint, "claude-opus-5-5", Value::Null), 128_000);
        assert_eq!(endpoint.lookups(), 0);
    }

    #[test]
    fn an_expired_alias_limit_is_refreshed_and_survives_a_failed_refresh() {
        if !in_child("an_expired_alias_limit_is_refreshed_and_survives_a_failed_refresh") {
            return;
        }
        let endpoint = endpoint(
            &[
                (200, r#"{"id":"claude-next-1","max_tokens":64000}"#),
                (200, r#"{"id":"claude-next-2","max_tokens":96000}"#),
                (529, "{}"),
                (200, r#"{"id":"claude-next-2","max_tokens":null}"#),
            ],
            REPLY,
        );
        let send = || sent(&endpoint, "claude-next", Value::Null);
        assert_eq!((send(), send(), endpoint.lookups()), (64_000, 64_000, 1));
        for lookups in 2..=4 {
            expire();
            assert_eq!((send(), send()), (96_000, 96_000));
            assert_eq!(endpoint.lookups(), lookups);
        }
    }

    #[test]
    fn unavailable_metadata_uses_the_documented_limit_or_the_compatibility_value() {
        if !in_child("unavailable_metadata_uses_the_documented_limit_or_the_compatibility_value") {
            return;
        }
        for failure in [
            (404, r#"{"error":{"type":"not_found_error"}}"#),
            (401, "{}"),
            (500, "{}"),
            (200, r#"{"max_tokens":null}"#),
            (200, r#"{"max_tokens":0}"#),
            (200, r#"{"id":"gateway-without-limits"}"#),
            (200, "<html>not an API</html>"),
        ] {
            for (model, expected) in [
                ("claude-future-9", 16_000),
                ("claude-haiku-4-5", 64_000),
                ("claude-opus-4-6", 128_000),
            ] {
                let endpoint = endpoint(&[failure], REPLY);
                assert_eq!(sent(&endpoint, model, Value::Null), expected, "{failure:?}");
                assert_eq!(sent(&endpoint, model, json!(8192)), 8192);
                assert_eq!(endpoint.lookups(), 1, "a failed lookup is not repeated");
            }
        }
    }

    #[test]
    fn an_expired_command_token_is_renewed_once_and_keeps_the_limit() {
        if !in_child("an_expired_command_token_is_renewed_once_and_keeps_the_limit") {
            return;
        }
        let directory = tempfile::tempdir().unwrap();
        let runs = directory.path().join("runs");
        std::env::remove_var("ANTHROPIC_API_KEY");
        std::env::set_var(
            "REAGENT_ANTHROPIC_API_KEY_COMMAND",
            format!(
                "echo run >> '{0}'; printf 'token-%s' $(wc -l < '{0}')",
                runs.display()
            ),
        );
        let endpoint = endpoint(&[(401, "{}"), (200, r#"{"max_tokens":70000}"#)], REPLY);
        for _ in 0..2 {
            assert_eq!(sent(&endpoint, "claude-future-9", Value::Null), 70_000);
        }
        let lookups = endpoint.lookups.lock().unwrap();
        assert_eq!(lookups.len(), 2);
        assert!(lookups[0].contains("x-api-key: token-1\r\n"));
        assert!(lookups[1].contains("x-api-key: token-2\r\n"));
    }

    #[test]
    fn a_retired_model_fails_with_the_messages_api_error() {
        if !in_child("a_retired_model_fails_with_the_messages_api_error") {
            return;
        }
        let missing = r#"{"type":"error","error":{"type":"not_found_error","message":"model: claude-3-opus-20240229"}}"#;
        let endpoint = endpoint(&[(404, missing)], (404, missing));
        std::env::set_var("REAGENT_ANTHROPIC_BASE_URL", &endpoint.url);
        let model = "claude-3-opus-20240229";
        let error = crate::provider::Provider::new(&json!({"provider":"anthropic","model":model}))
            .unwrap()
            .generate(&json!({"model":model,"history":[]}))
            .unwrap_err();
        assert_eq!(
            error.message,
            format!("provider returned HTTP 404: model: {model}")
        );
    }

    #[test]
    fn limits_are_kept_apart_by_endpoint_credential_and_wire_name() {
        if !in_child("limits_are_kept_apart_by_endpoint_credential_and_wire_name") {
            return;
        }
        let model = "claude-future-9";
        let send = |endpoint: &Endpoint| sent(endpoint, model, Value::Null);
        let limits = [
            (200, r#"{"max_tokens":20000}"#),
            (200, r#"{"max_tokens":30000}"#),
            (200, r#"{"max_tokens":40000}"#),
        ];
        let first = endpoint(&limits, REPLY);
        let second = endpoint(&[(200, r#"{"max_tokens":50000}"#)], REPLY);
        assert_eq!((send(&first), send(&second)), (20_000, 50_000));
        std::env::remove_var("ANTHROPIC_API_KEY");
        std::env::set_var("ANTHROPIC_AUTH_TOKEN", "fixture-bearer");
        assert_eq!(send(&first), 30_000);
        std::env::set_var("REAGENT_ANTHROPIC_MODEL_PREFIX", "vendor/");
        assert_eq!(send(&first), 40_000);
        std::env::remove_var("REAGENT_ANTHROPIC_MODEL_PREFIX");
        std::env::remove_var("ANTHROPIC_AUTH_TOKEN");
        std::env::set_var("ANTHROPIC_API_KEY", KEY);
        assert_eq!((send(&first), send(&second)), (20_000, 50_000));
        let lookups = first.lookups.lock().unwrap();
        assert_eq!(lookups.len(), 3);
        assert!(lookups[1].contains("authorization: bearer fixture-bearer\r\n"));
        assert!(!lookups[1].contains("x-api-key"));
        assert!(lookups[2].starts_with(&format!("get /v1/models/vendor%2f{model} ")));
    }
}
