use super::{http::Http, protocol, Error, Object};
use crate::session_api::{McpAuthMode, McpCallReview, McpHostServer, McpTokenSource, RunObserver};
use crate::tools::{fail, outcome};
use base64::{engine::general_purpose::STANDARD, Engine};
use serde::Deserialize;
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::borrow::Cow;
use std::collections::{BTreeMap, BTreeSet};
use std::future::{poll_fn, Future};
use std::sync::atomic::{AtomicBool, Ordering};
use std::task::Poll;
use std::time::{Duration, Instant};
use uuid::Uuid;

const MAX_ARGUMENTS: usize = 16 * 1024;
const MAX_DATA: usize = 32 * 1024;
const MAX_IMAGE_BYTES: usize = 8 * 1024 * 1024;
const MAX_TOTAL_IMAGE_BYTES: usize = 8 * 1024 * 1024;
// Room for a cache-generated descriptor including its share of JSON field/array overhead.
const PREVIEW_FIELD_BYTES: usize = 256;
const PAGE_SIZE: usize = 25;
const SUMMARY_BYTES: usize = 512;
const CATALOG_TTL: Duration = Duration::from_secs(5 * 60);
// Longer than the two-minute consent wait: a catalog admitted before review is current at the claim.
const REVIEW_MARGIN: Duration = Duration::from_secs(150);
const TOKEN_TIMEOUT: Duration = Duration::from_secs(15);
const CANCEL_POLL: Duration = Duration::from_millis(20);

/// The opening's selected endpoints, with private and nonserializable live state.
pub(crate) struct Discovery {
    servers: BTreeMap<String, Selected>,
    image_results: bool,
}

struct Selected {
    url: reqwest::Url,
    http: Http,
    connection: protocol::Connection,
    catalog: Option<Catalog>,
    read_only_tools: Vec<String>,
    /// The operator's own words about this server, trusted unlike anything the server sends.
    description: Option<String>,
    /// Binds revisions to this opening; absent until a tool is described.
    revision_key: Option<Uuid>,
    /// The only tools the model may see, when the host chose them.
    tools: Option<Vec<String>>,
    token_source: Option<McpTokenSource>,
    /// Whether the server answered HTTP 401 to the token in use.
    token_rejected: bool,
}

struct Catalog {
    tools: protocol::Tools,
    expires: Instant,
    cursors: BTreeMap<usize, Uuid>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ListArguments {
    server: String,
    #[serde(default, deserialize_with = "super::present_string")]
    cursor: Option<String>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct DescribeArguments {
    server: String,
    tool: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct CallArguments {
    server: String,
    tool: String,
    revision: String,
    arguments_json: String,
}

impl CallArguments {
    fn parse(raw: &str) -> Result<(Self, Value), Error> {
        let invalid = |message| Error::new("invalid_arguments", message);
        if raw.len() > MAX_ARGUMENTS {
            return Err(invalid("MCP call arguments exceed 16 KiB"));
        }
        let Object(args) = serde_json::from_str::<Object<Self>>(raw).map_err(|_| {
            invalid("mcp_call requires exactly server, tool, revision, and arguments_json strings")
        })?;
        if !super::valid_alias(&args.server)
            || !protocol::valid_name(&args.tool)
            || args.revision.is_empty()
        {
            return Err(invalid(
                "mcp_call requires a valid server alias, tool name, and nonempty revision",
            ));
        }
        let arguments = protocol::parse_json(args.arguments_json.as_bytes())
            .ok()
            .filter(Value::is_object)
            .ok_or_else(|| invalid("arguments_json must be a JSON object without duplicate keys and at most 64 levels deep"))?;
        if encoded_len(&arguments) > MAX_ARGUMENTS {
            return Err(invalid("MCP call arguments exceed 16 KiB"));
        }
        Ok((args, arguments))
    }
}

impl Discovery {
    /// Snapshot endpoint credentials and trust at open without contacting any server.
    pub(crate) fn open(
        aliases: &[String],
        host_servers: &[McpHostServer],
        image_results: bool,
    ) -> Result<Option<Self>, String> {
        if aliases.is_empty() && host_servers.is_empty() {
            return Ok(None);
        }
        let mut names = BTreeSet::new();
        for alias in aliases.iter().chain(host_servers.iter().map(|s| &s.alias)) {
            if !super::valid_alias(alias) {
                return Err("MCP server aliases must match [a-z][a-z0-9_-]{0,31}".into());
            }
            if !names.insert(alias) {
                return Err(format!("duplicate MCP server selection {alias}"));
            }
        }
        let mut selected: BTreeMap<_, super::Server> = host_servers
            .iter()
            .map(|host| (&host.alias, host.clone().into()))
            .collect();
        if !aliases.is_empty() {
            let mut config = super::servers()?;
            for alias in aliases {
                let server = config
                    .remove(alias)
                    .ok_or_else(|| format!("MCP server {alias} is not configured in mcp.json"))?;
                selected.insert(alias, server);
            }
        }
        let mut validated = Vec::with_capacity(selected.len());
        for (alias, server) in selected {
            let (url, _, _) = server
                .validated()
                .map_err(|e| format!("MCP server {alias}: {e}"))?;
            let endpoint = Http::endpoint(&url).map_err(|e| format!("MCP server {alias}: {e}"))?;
            validated.push((alias, server, url, endpoint));
        }
        let mut servers = BTreeMap::new();
        for (alias, server, url, endpoint) in validated {
            let http = Http::new(
                endpoint,
                server.ca_file.as_deref(),
                server.bearer_env.as_deref(),
            )
            .map_err(|e| format!("MCP server {alias}: {e}"))?;
            servers.insert(
                alias.clone(),
                Selected {
                    url,
                    http,
                    connection: protocol::Connection::default(),
                    catalog: None,
                    read_only_tools: server.read_only_tools,
                    description: server.description,
                    revision_key: None,
                    tools: server.tools,
                    token_source: server.token,
                    token_rejected: false,
                },
            );
        }
        Ok(Some(Self {
            servers,
            image_results,
        }))
    }

    /// Names each enabled server for the model, in alias order, with the operator's description.
    pub(crate) fn labels(&self) -> Vec<String> {
        self.servers
            .iter()
            .map(|(alias, server)| match &server.description {
                Some(note) => format!("{alias} (operator's note: {note})"),
                None => alias.clone(),
            })
            .collect()
    }

    /// Discloses configured destinations and what discovery shares before inference.
    pub(crate) fn notice(&self) -> String {
        let destinations = self
            .servers
            .iter()
            .map(|(alias, server)| {
                format!("{alias} ({})", crate::errors::quote(server.url.as_str()))
            })
            .collect::<Vec<_>>()
            .join(", ");
        format!("MCP discovery enabled: {destinations}. Selected servers can share untrusted tool metadata with the model provider and in Session history; discovery does not invoke remote tools.")
    }

    /// Retires catalog generations and live sessions without reloading local settings.
    pub(crate) fn clear(&mut self) {
        let closing: Vec<_> = self
            .servers
            .values_mut()
            .filter_map(|server| {
                server.catalog = None;
                server.revision_key = None;
                server
                    .connection
                    .retire()
                    .map(|id| (server.http.clone(), id))
            })
            .collect();
        if !closing.is_empty() {
            let _ = super::with_runtime(|runtime| {
                runtime.block_on(async move {
                    let mut deletes = tokio::task::JoinSet::new();
                    for (http, id) in closing {
                        deletes.spawn(async move { protocol::delete(&http, id).await });
                    }
                    let _ = tokio::time::timeout(protocol::CLEANUP_TIMEOUT, async {
                        while deletes.join_next().await.is_some() {}
                    })
                    .await;
                })
            });
        }
    }

    /// Dispatches one fixed discovery ToolCall, never a remote tool invocation.
    pub(crate) fn execute(&mut self, name: &str, arguments: &str, cancelled: &AtomicBool) -> Value {
        if arguments.len() > MAX_ARGUMENTS {
            return fail("invalid_arguments", "MCP discovery arguments exceed 16 KiB");
        }
        let (alias, cursor, tool) = match name {
            "mcp_list" => match serde_json::from_str::<Object<ListArguments>>(arguments) {
                Ok(Object(args)) if args.cursor.as_ref().is_none_or(|v| !v.is_empty()) => {
                    (args.server, args.cursor, None)
                }
                _ => {
                    return fail(
                        "invalid_arguments",
                        "mcp_list requires an object with server and optional nonempty cursor",
                    )
                }
            },
            "mcp_describe" => match serde_json::from_str::<Object<DescribeArguments>>(arguments) {
                Ok(Object(args)) if protocol::valid_name(&args.tool) => {
                    (args.server, None, Some(args.tool))
                }
                _ => {
                    return fail(
                        "invalid_arguments",
                        "mcp_describe requires an object with server and a valid tool name",
                    )
                }
            },
            _ => return fail("permission_denied", "only MCP discovery is enabled"),
        };
        if !super::valid_alias(&alias) {
            return fail("invalid_arguments", "server must be a valid MCP alias");
        }
        let Some(server) = self.servers.get_mut(&alias) else {
            return fail(
                "permission_denied",
                "select this MCP server at Session open to discover its tools",
            );
        };
        match server.execute(&alias, cursor.as_deref(), tool.as_deref(), cancelled) {
            Ok((data, truncated)) => {
                let mut result = outcome(true, "ok", "", data, "none");
                result["truncated"] = Value::Bool(truncated);
                result
            }
            Err(error) => fail(error.code, &error.message),
        }
    }

    /// Reviews a previously described tool and uses the claimed payload for one remote call.
    pub(crate) fn invoke(
        &mut self,
        arguments: &str,
        call_id: &str,
        observer: &RunObserver,
        cancelled: &AtomicBool,
        provider_delivers_images: bool,
        trace: impl FnOnce(Value),
    ) -> Value {
        let (args, arguments) = match CallArguments::parse(arguments) {
            Ok(parsed) => parsed,
            Err(error) => return fail(error.code, &error.message),
        };
        let Some(server) = self.servers.get_mut(&args.server) else {
            return fail(
                "permission_denied",
                "select this MCP server at Session open to use its tools",
            );
        };
        if let Err(error) = server.admit(&args.server, &args.tool, &args.revision, cancelled) {
            return fail(error.code, &error.message);
        }
        let review = McpCallReview {
            call_id: call_id.to_owned(),
            server: args.server,
            endpoint: server.url.as_str().to_owned(),
            auth_mode: if server.http.token().is_some() {
                McpAuthMode::Bearer
            } else {
                McpAuthMode::Anonymous
            },
            tool: args.tool,
            revision: args.revision,
            arguments,
        };
        let mut revision_error = None;
        // Only the operator's exact registration can waive review, never server annotations.
        let registered = server.read_only_tools.contains(&review.tool);
        let approved = observer.request_mcp_consent(review, registered, |candidate| {
            let call = &candidate.call;
            revision_error = server
                .check_revision(&call.server, &call.tool, &call.revision)
                .err();
            revision_error.is_none()
        });
        let call = match approved {
            Ok(approved) => approved.call,
            Err(_) if revision_error.is_some() => {
                let error = revision_error.unwrap();
                return fail(error.code, &error.message);
            }
            Err(error) if error.code == "invalid_argument" => {
                return fail(
                    "invalid_arguments",
                    "MCP request cannot be reviewed in full",
                );
            }
            Err(_) => {
                return fail(
                    "permission_denied",
                    "MCP call was not approved for dispatch",
                )
            }
        };
        if let Err(error) = server.check_revision(&call.server, &call.tool, &call.revision) {
            return fail(error.code, &error.message);
        }
        server.invoke(
            call,
            cancelled,
            self.image_results && provider_delivers_images,
            trace,
        )
    }
}

impl Selected {
    fn execute(
        &mut self,
        alias: &str,
        cursor: Option<&str>,
        tool: Option<&str>,
        cancelled: &AtomicBool,
    ) -> Result<(Value, bool), Error> {
        if self
            .catalog
            .as_ref()
            .is_some_and(|c| Instant::now() >= c.expires)
        {
            self.catalog = None;
        }
        if cancelled.load(Ordering::Relaxed) {
            return Err(cancelled_error());
        }
        if self.catalog.is_none() && cursor.is_none() {
            self.refresh(cancelled)?;
        }
        if let Some(tool) = tool {
            let key = *self.revision_key.get_or_insert_with(Uuid::new_v4);
            return self.describe(alias, tool, key);
        }
        let secrets = Secrets {
            token: self.http.token(),
            session_id: self.connection.session_id(),
        };
        let catalog = self.catalog.as_mut().ok_or_else(stale_cursor)?;
        let offset = match cursor {
            Some(cursor) => {
                let id = Uuid::parse_str(cursor).map_err(|_| stale_cursor())?;
                if id.to_string() != cursor {
                    return Err(stale_cursor());
                }
                catalog
                    .cursors
                    .iter()
                    .find_map(|(&offset, &local)| (local == id).then_some(offset))
                    .ok_or_else(stale_cursor)?
            }
            None => 0,
        };
        Ok(catalog.list(alias, offset, secrets))
    }

    /// Asks the host for the token the next requests will carry.
    fn authorize(&mut self, cancelled: &AtomicBool) -> Result<(), Error> {
        let Some(source) = self.token_source.clone() else {
            return Ok(());
        };
        let rejected = self
            .http
            .token()
            .filter(|_| self.token_rejected)
            .map(str::to_owned);
        let token = super::with_runtime(|runtime| {
            runtime.block_on(cancellable(
                async {
                    // The host may refresh over the network, which must not hold up cancellation.
                    let answer =
                        tokio::task::spawn_blocking(move || (source.0)(rejected.as_deref()));
                    match tokio::time::timeout(TOKEN_TIMEOUT, answer).await {
                        Ok(Ok(answer)) => answer.map_err(|text| Error::new("mcp_auth", text)),
                        Ok(Err(_)) => Err(Error::new(
                            "mcp_auth",
                            "the host's MCP token source panicked",
                        )),
                        Err(_) => Err(Error::new(
                            "mcp_timeout",
                            "the host did not supply an MCP token within 15 seconds",
                        )),
                    }
                },
                cancelled,
                "MCP authorization was cancelled",
            ))
        })??;
        if self.http.set_token(&token)? {
            // Metadata that echoes the old token could no longer be redacted.
            self.catalog = None;
        }
        self.token_rejected = false;
        Ok(())
    }

    /// Fetches a complete catalog, replacing the previous generation only on success.
    fn refresh(&mut self, cancelled: &AtomicBool) -> Result<(), Error> {
        self.authorize(cancelled)?;
        let discovered = super::with_runtime(|runtime| {
            runtime.block_on(cancellable(
                protocol::discover(&self.http, &mut self.connection),
                cancelled,
                "MCP discovery was cancelled",
            ))
        })?;
        self.token_rejected = matches!(&discovered, Err(e) if e.code == "mcp_unauthorized");
        let mut tools = discovered?;
        if cancelled.load(Ordering::Relaxed) {
            return Err(cancelled_error());
        }
        if let Some(offered) = &self.tools {
            tools.retain(|name, _| offered.contains(name));
        }
        self.catalog = Some(Catalog {
            tools,
            expires: Instant::now() + CATALOG_TTL,
            cursors: BTreeMap::new(),
        });
        Ok(())
    }

    fn describe(&self, alias: &str, tool: &str, key: Uuid) -> Result<(Value, bool), Error> {
        let secrets = Secrets {
            token: self.http.token(),
            session_id: self.connection.session_id(),
        };
        let registered = self.read_only_tools.iter().any(|name| name == tool);
        self.catalog
            .as_ref()
            .filter(|c| Instant::now() < c.expires)
            .ok_or_else(stale_revision)?
            .describe(alias, tool, secrets, registered, key)
    }

    /// Checks a revision against a catalog that stays current through review.
    fn admit(
        &mut self,
        alias: &str,
        tool: &str,
        revision: &str,
        cancelled: &AtomicBool,
    ) -> Result<(), Error> {
        // Without a description in this opening there is no revision to honor, so do not connect.
        if self.revision_key.is_none() {
            return Err(stale_revision());
        }
        if self
            .catalog
            .as_ref()
            .is_none_or(|c| Instant::now() + REVIEW_MARGIN >= c.expires)
        {
            self.refresh(cancelled)?;
        }
        self.check_revision(alias, tool, revision)
    }

    /// A revision holds while the tool the model was shown is unchanged in the current catalog.
    fn check_revision(&self, alias: &str, tool: &str, revision: &str) -> Result<(), Error> {
        let key = self.revision_key.ok_or_else(stale_revision)?;
        let (current, _) = self.describe(alias, tool, key)?;
        if current["revision"] != revision {
            return Err(stale_revision());
        }
        Ok(())
    }

    fn invoke(
        &mut self,
        call: McpCallReview,
        cancelled: &AtomicBool,
        image_results: bool,
        trace: impl FnOnce(Value),
    ) -> Value {
        let mut state = protocol::CallState::default();
        let session_id = self.connection.session_id().map(str::to_owned);
        let start = Instant::now();
        let result = self.authorize(cancelled).and_then(|()| {
            super::with_runtime(|runtime| {
                runtime.block_on(cancellable(
                    protocol::invoke(
                        &self.http,
                        &mut self.connection,
                        &mut state,
                        &call.tool,
                        call.arguments,
                        image_results,
                    ),
                    cancelled,
                    "MCP call was cancelled",
                ))
            })?
        });
        let latency_ms = start.elapsed().as_millis();
        self.token_rejected |= state.unauthorized;
        if state.catalog_invalidated {
            self.catalog = None;
        }
        let secrets = Secrets {
            token: self.http.token(),
            session_id: session_id.as_deref(),
        };
        let alias = secrets.redact(&call.server);
        let result = match result.and_then(|remote| {
            call_outcome(
                &alias,
                &call.tool,
                remote,
                secrets,
                image_results && !cancelled.load(Ordering::Relaxed),
            )
        }) {
            Ok(result) => result,
            Err(error) if state.dispatched_body_bytes.is_some() && !state.unauthorized => outcome(
                false,
                "mcp_effect_unknown",
                &format!(
                    "MCP call effects are uncertain; inspect before trying again: {}",
                    error.message
                ),
                error
                    .rpc_code
                    .map_or(Value::Null, |code| json!({"rpc_code": code})),
                "unknown",
            ),
            Err(error) => fail(error.code, &error.message),
        };
        trace(json!({
            "call_id": call.call_id,
            "server": alias,
            "tool": call.tool,
            "latency_ms": latency_ms,
            "request_body_bytes_dispatched": state.dispatched_body_bytes.unwrap_or(0),
            "response_body_bytes_seen": state.response_bytes_seen,
            "code": result["code"],
            "effect": result["effect"],
            "omitted": result["data"]["omitted"].as_array().map_or(&[][..], Vec::as_slice),
        }));
        result
    }
}

impl Catalog {
    fn list(&mut self, alias: &str, offset: usize, secrets: Secrets<'_>) -> (Value, bool) {
        let mut tools = Vec::new();
        let mut skipped_sensitive_name = false;
        let mut next = None;
        for (index, (name, tool)) in self.tools.iter().enumerate().skip(offset) {
            if secrets.matches(name) {
                // A redacted identifier may collide with another tool and cannot be selected.
                skipped_sensitive_name = true;
                continue;
            }
            if tools.len() == PAGE_SIZE {
                next = Some(index);
                break;
            }
            let description = secrets.redact(&tool.description);
            let end = description.floor_char_boundary(SUMMARY_BYTES);
            let truncated = description != tool.description || end < description.len();
            tools.push((
                index,
                json!({"tool": name, "description": &description[..end]}),
                truncated,
            ));
        }
        loop {
            // Size the future cursor before minting it, so retries keep the same page shape.
            let sample = next.map(|_| Uuid::nil().to_string());
            let data = json!({"server": alias, "tools": tools.iter().map(|(_, entry, _)| entry).collect::<Vec<_>>(), "next_cursor": sample});
            if encoded_len(&data) <= MAX_DATA {
                let mut data = data;
                data["next_cursor"] = json!(next.map(|index| self
                    .cursors
                    .entry(index)
                    .or_insert_with(Uuid::new_v4)
                    .to_string()));
                return (
                    data,
                    skipped_sensitive_name || tools.iter().any(|(_, _, truncated)| *truncated),
                );
            }
            // At least one entry fits because name, server and summary are individually bounded.
            next = tools.pop().map(|(index, _, _)| index);
        }
    }

    fn describe(
        &self,
        alias: &str,
        name: &str,
        secrets: Secrets<'_>,
        registered: bool,
        key: Uuid,
    ) -> Result<(Value, bool), Error> {
        let tool = self
            .tools
            .get(name)
            .filter(|_| !secrets.matches(name))
            .ok_or_else(|| {
                Error::new(
                    "mcp_tool_not_found",
                    "tool is not available in this MCP catalog; list the server's tools",
                )
            })?;
        let description = secrets.redact(&tool.description);
        let mut truncated = description != tool.description;
        let mut schema = tool.schema.clone();
        if contains_internal_encoding(&schema) {
            return Err("MCP input schema contains an unsupported internal encoding marker".into());
        }
        if !secrets.redact_json(&mut schema, &mut truncated) {
            return Err(
                "MCP input schema contains a protected value and cannot be shown safely".into(),
            );
        }
        let mut data = json!({"server": alias, "tool": name, "description": description,
            "input_schema": schema});
        // Hash exactly what the model is shown, so a refreshed but unchanged tool keeps its revision.
        let digest = Sha256::new()
            .chain_update(key.as_bytes())
            .chain_update(serde_json::to_vec(&data).expect("JSON values are serializable"))
            .finalize();
        data["revision"] = json!(format!("{digest:x}")[..32]);
        if registered {
            data["preapproved_read_only"] = json!(true);
        }
        if encoded_len(&data) > MAX_DATA {
            return Err(Error::new(
                "mcp_limit",
                "MCP tool description and input schema exceed 32 KiB",
            ));
        }
        Ok((data, truncated))
    }
}

fn stale_revision() -> Error {
    Error::new(
        "mcp_stale",
        "MCP tool revision is stale; describe the tool again",
    )
}

fn stale_cursor() -> Error {
    Error::new(
        "mcp_stale",
        "MCP list cursor is stale or belongs to another catalog; list without a cursor",
    )
}

fn cancelled_error() -> Error {
    Error::new("mcp_timeout", "MCP discovery was cancelled")
}

async fn cancellable<T>(
    work: impl Future<Output = Result<T, Error>>,
    cancelled: &AtomicBool,
    message: &'static str,
) -> Result<T, Error> {
    let mut work = std::pin::pin!(work);
    let mut tick = tokio::time::interval(CANCEL_POLL);
    poll_fn(|cx| {
        // Register a bounded wakeup even if the peer has stopped sending bytes.
        if tick.poll_tick(cx).is_ready() {
            cx.waker().wake_by_ref();
        }
        if cancelled.load(Ordering::Acquire) {
            return Poll::Ready(Err(Error::new("mcp_timeout", message)));
        }
        work.as_mut().poll(cx)
    })
    .await
}

fn encoded_len(value: &Value) -> usize {
    serde_json::to_vec(value)
        .expect("JSON values are serializable")
        .len()
}

#[derive(Clone, Copy)]
struct Secrets<'a> {
    token: Option<&'a str>,
    session_id: Option<&'a str>,
}

impl Secrets<'_> {
    fn matches(self, text: &str) -> bool {
        [self.token, self.session_id]
            .into_iter()
            .flatten()
            .any(|secret| text.contains(secret))
    }

    fn redact<'a>(self, text: &'a str) -> Cow<'a, str> {
        // A valid secret can be as short as one character, or match the marker itself.
        let marker = if self.matches("[redacted]") {
            "…"
        } else {
            "[redacted]"
        };
        let mut out = Cow::Borrowed(text);
        for secret in [self.token, self.session_id].into_iter().flatten() {
            if out.contains(secret) {
                out = Cow::Owned(out.replace(secret, marker));
            }
        }
        if self.matches(&out) {
            return Cow::Borrowed("…");
        }
        out
    }

    fn redact_json(self, value: &mut Value, truncated: &mut bool) -> bool {
        if self.token.is_none() && self.session_id.is_none() {
            return true;
        }
        match value {
            // Renaming keys can change semantics or collapse distinct keys.
            Value::Object(fields) => fields
                .iter_mut()
                .all(|(key, value)| !self.matches(key) && self.redact_json(value, truncated)),
            Value::Array(items) => items
                .iter_mut()
                .all(|item| self.redact_json(item, truncated)),
            Value::String(text) => {
                let redacted = self.redact(text);
                if redacted != text.as_str() {
                    *text = redacted.into_owned();
                    *truncated = true;
                }
                // Escaping can produce a protected spelling even after redacting decoded text.
                !self.matches(&serde_json::to_string(text).expect("strings are serializable"))
            }
            // Omit the whole object rather than changing a non-string scalar's type or value.
            Value::Number(number) => !self.matches(&number.to_string()),
            Value::Bool(flag) => !self.matches(if *flag { "true" } else { "false" }),
            Value::Null => !self.matches("null"),
        }
    }
}

fn contains_internal_encoding(value: &Value) -> bool {
    match value {
        Value::Object(fields) => {
            crate::raw::bytes(value).is_some()
                || crate::raw::string_bytes(value).is_some()
                || fields.values().any(contains_internal_encoding)
        }
        Value::Array(items) => items.iter().any(contains_internal_encoding),
        _ => false,
    }
}

fn call_outcome(
    alias: &str,
    tool: &str,
    mut remote: Value,
    secrets: Secrets<'_>,
    image_results: bool,
) -> Result<Value, Error> {
    let is_error = match remote.get("isError") {
        None => false,
        Some(value) => value
            .as_bool()
            .ok_or("MCP CallToolResult isError must be boolean")?,
    };
    let (code, message) = if is_error {
        ("mcp_tool_error", "MCP server reported a tool error")
    } else {
        ("ok", "")
    };
    let mut structured = match remote.get_mut("structuredContent") {
        None => Value::Null,
        Some(value) if value.is_object() => value.take(),
        Some(_) => return Err("MCP CallToolResult structuredContent must be an object".into()),
    };
    let blocks = remote["content"]
        .as_array()
        .ok_or("MCP CallToolResult requires a content array")?;
    // Reserve space for all possible omission markers before filling the encoded result.
    let mut result = outcome(
        !is_error,
        code,
        message,
        json!({
            "server": alias, "tool": tool, "text": [], "structured_content": null,
            "omitted": ["audio", "image", "resource", "resource_link", "structured_content", "text", "unsupported"],
        }),
        "applied",
    );
    let image_blocks = || blocks.iter().filter(|b| b["type"] == "image");
    let admit_images = image_results && !is_error;
    let mut left = MAX_DATA - encoded_len(&result);
    if admit_images {
        let slots = image_blocks()
            .take(crate::image_context::MAX_PREVIEWS)
            .count();
        if slots != 0 {
            // A singleton is also published under the legacy `preview` field.
            left -= PREVIEW_FIELD_BYTES * slots.max(2);
        }
    }
    let mut omitted = BTreeSet::new();
    if !structured.is_null() {
        let mut redacted = false;
        let safe = !contains_internal_encoding(&structured)
            && secrets.redact_json(&mut structured, &mut redacted);
        let bytes = encoded_len(&structured).saturating_sub(4); // Replaces null.
        let kept = safe && bytes <= left;
        if kept {
            result["data"]["structured_content"] = structured;
            left -= bytes;
        }
        if redacted || !kept {
            omitted.insert("structured_content");
        }
    }
    let mut text = Vec::new();
    let mut text_full = false;
    for block in blocks {
        let kind = block["type"]
            .as_str()
            .filter(|kind| !kind.is_empty())
            .ok_or("MCP CallToolResult content blocks require a type")?;
        if kind == "image" {
            continue;
        }
        if kind != "text" {
            omitted.insert(omitted_kind(kind, block)?);
            continue;
        }
        let source = block["text"]
            .as_str()
            .ok_or("MCP text content requires a string")?;
        let separator = usize::from(!text.is_empty());
        if text_full || left < separator + 2 {
            omitted.insert("text");
            text_full = true;
            continue;
        }
        let redacted = secrets.redact(source);
        let (prefix, bytes) = clip_text(&redacted, left - separator);
        text_full = prefix.len() < redacted.len();
        if text_full || redacted != source {
            omitted.insert("text");
        }
        text.push(Value::String(prefix.to_owned()));
        left -= bytes + separator;
    }
    // Publish only after validating the rest of the result, and never publish remote image bytes.
    let mut previews = Vec::new();
    let mut image_bytes_left = MAX_TOTAL_IMAGE_BYTES;
    for block in image_blocks() {
        if !admit_images || previews.len() == crate::image_context::MAX_PREVIEWS {
            omitted.insert("image");
            break;
        }
        match image_preview(block, image_bytes_left) {
            Some((preview, size)) => {
                previews.push(preview);
                image_bytes_left -= size;
            }
            None => {
                omitted.insert("image");
            }
        }
    }
    if let [preview] = previews.as_slice() {
        result["data"]["preview"] = preview.clone();
    }
    if !previews.is_empty() {
        result["data"]["previews"] = Value::Array(previews);
    }
    result["data"]["text"] = Value::Array(text);
    result["data"]["omitted"] = json!(omitted);
    result["truncated"] = Value::Bool(!omitted.is_empty());
    Ok(result)
}

fn image_preview(block: &Value, total_left: usize) -> Option<(Value, usize)> {
    let declared = match block["mimeType"].as_str()? {
        "image/jpeg" => image::ImageFormat::Jpeg,
        "image/png" => image::ImageFormat::Png,
        "image/webp" => image::ImageFormat::WebP,
        _ => return None,
    };
    let encoded = block["data"].as_str()?;
    let max_bytes = MAX_IMAGE_BYTES.min(total_left);
    if encoded.len() > max_bytes.div_ceil(3) * 4 {
        return None;
    }
    let bytes = STANDARD.decode(encoded).ok()?;
    if bytes.len() > max_bytes || image::guess_format(&bytes).ok()? != declared {
        return None;
    }
    let prepared = crate::images::prepare(&bytes).ok()?;
    Some((crate::images::store(&prepared).ok()?, bytes.len()))
}

fn omitted_kind(kind: &str, block: &Value) -> Result<&'static str, Error> {
    let valid_media = || block["data"].is_string() && block["mimeType"].is_string();
    match kind {
        "audio" if valid_media() => Ok("audio"),
        "resource_link" if block["uri"].is_string() && block["name"].is_string() => {
            Ok("resource_link")
        }
        "resource"
            if block["resource"]["uri"].is_string()
                && (block["resource"]["text"].is_string()
                    || block["resource"]["blob"].is_string()) =>
        {
            Ok("resource")
        }
        "audio" | "resource_link" | "resource" => Err("MCP content block is malformed".into()),
        _ => Ok("unsupported"),
    }
}

fn clip_text(text: &str, budget: usize) -> (&str, usize) {
    let encoded = |prefix: &str| {
        serde_json::to_vec(prefix)
            .expect("strings are serializable")
            .len()
    };
    if text.len() <= budget {
        let bytes = encoded(text);
        if bytes <= budget {
            return (text, bytes);
        }
    }
    // Encoded string size, including quotes and JSON escapes, grows monotonically.
    let (mut low, mut high) = (0, text.len().min(budget));
    while low < high {
        let mid = (low + high).div_ceil(2);
        let prefix = &text[..text.floor_char_boundary(mid)];
        if encoded(prefix) <= budget {
            low = mid;
        } else {
            high = mid - 1;
        }
    }
    let prefix = &text[..text.floor_char_boundary(low)];
    (prefix, encoded(prefix))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::{BufRead, BufReader, Read, Write};
    use std::net::{TcpListener, TcpStream};
    use std::thread;

    fn fixture() -> (Discovery, TcpListener) {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        listener.set_nonblocking(true).unwrap();
        let url = super::super::endpoint(&format!("http://{}/mcp", listener.local_addr().unwrap()))
            .unwrap();
        let http = Http::new(Http::endpoint(&url).unwrap(), None, None).unwrap();
        (
            Discovery {
                image_results: false,
                servers: BTreeMap::from([(
                    "local".into(),
                    Selected {
                        url,
                        http,
                        connection: protocol::Connection::default(),
                        catalog: None,
                        read_only_tools: Vec::new(),
                        description: None,
                        revision_key: None,
                        tools: None,
                        token_source: None,
                        token_rejected: false,
                    },
                )]),
            },
            listener,
        )
    }

    fn call(discovery: &mut Discovery, name: &str, args: Value) -> Value {
        discovery.execute(name, &args.to_string(), &AtomicBool::new(false))
    }

    fn list(discovery: &mut Discovery) -> Value {
        call(discovery, "mcp_list", json!({"server":"local"}))
    }

    #[test]
    fn calls_parse_one_complete_object_without_hidden_fields() {
        let args = |inner: &str| {
            json!({
                "server": "local", "tool": "lookup", "revision": "r1", "arguments_json": inner,
            })
        };
        let mut extra = args("{}");
        extra["workspace"] = json!("/other");
        for invalid in [
            extra.to_string(),
            r#"{"server":"local","server":"other","tool":"lookup","revision":"r1","arguments_json":"{}"}"#.into(),
            args(r#"{"argument":[{"key":1,"\u006bey":2}]}"#).to_string(),
            args("[]").to_string(),
            args("{} {}").to_string(),
            args(&format!("{{\"nested\":{}null{}}}", "[".repeat(64), "]".repeat(64))).to_string(),
            args(&json!({"oversize":"x".repeat(MAX_ARGUMENTS)}).to_string()).to_string(),
        ] {
            assert!(matches!(CallArguments::parse(&invalid), Err(e) if e.code == "invalid_arguments"));
        }
        let inner = r#"{"workspace":"remote","nested":[{"key":1}]}"#;
        let (_, arguments) = CallArguments::parse(&args(inner).to_string()).unwrap();
        assert_eq!(arguments.to_string(), inner);
    }

    #[test]
    fn call_result_reserves_omissions_and_keeps_only_safe_complete_structured_data() {
        let secrets = Secrets {
            token: Some("token-echo"),
            session_id: Some("session-echo"),
        };
        let result = call_outcome(
            "local",
            "lookup",
            json!({
                "isError": true,
                "structuredContent": {"oversize": "x".repeat(MAX_DATA)},
                "content": [
                    {"type":"text","text":"token-echo plus session-echo"},
                    {"type":"text","text":"\0é🎶".repeat(MAX_DATA)},
                    {"type":"image","mimeType":"image/png","data":"many bytes"},
                    {"type":"session-echo"},
                ],
            }),
            secrets,
            true,
        )
        .unwrap();
        assert_eq!(result["effect"], "applied");
        assert_eq!(result["code"], "mcp_tool_error");
        assert_eq!(result["truncated"], true);
        assert!(encoded_len(&result) <= MAX_DATA);
        assert_eq!(
            result["data"]["omitted"],
            json!(["image", "structured_content", "text", "unsupported"])
        );
        assert!(result["data"]["structured_content"].is_null());
        assert_eq!(result["data"]["text"][0], "[redacted] plus [redacted]");
        let long = result["data"]["text"][1].as_str().unwrap();
        assert!(!long.is_empty());
        assert!("\0é🎶".repeat(MAX_DATA).starts_with(long));
        for (structured, expected) in [
            (
                json!({"echo": "session-echo", "nested": [1, false]}),
                json!({"echo": "[redacted]", "nested": [1, false]}),
            ),
            (json!({"session-echo": 1}), Value::Null),
        ] {
            let result = call_outcome(
                "local",
                "lookup",
                json!({"structuredContent": structured, "content": []}),
                secrets,
                false,
            )
            .unwrap();
            assert_eq!(result["data"]["structured_content"], expected);
            assert_eq!(result["data"]["omitted"], json!(["structured_content"]));
        }
    }

    #[test]
    fn call_result_omits_structured_output_with_protected_scalar_spellings() {
        for (secrets, scalar) in [
            (
                Secrets {
                    token: Some("487231"),
                    session_id: None,
                },
                json!(14872310),
            ),
            (
                Secrets {
                    token: None,
                    session_id: Some("917643"),
                },
                json!(917643),
            ),
            (
                Secrets {
                    token: Some("true"),
                    session_id: None,
                },
                json!(true),
            ),
            (
                Secrets {
                    token: None,
                    session_id: Some("null"),
                },
                Value::Null,
            ),
            (
                Secrets {
                    token: None,
                    session_id: Some(r"\n"),
                },
                json!("line\nbreak"),
            ),
        ] {
            let result = call_outcome(
                "local",
                "lookup",
                json!({"structuredContent": {"nested": [0, scalar]}, "content": []}),
                secrets,
                false,
            )
            .unwrap();
            assert_eq!(result["code"], "ok");
            assert!(result["data"]["structured_content"].is_null());
            assert_eq!(result["data"]["omitted"], json!(["structured_content"]));
            assert_eq!(result["truncated"], true);
        }
    }

    #[test]
    fn invalid_image_does_not_change_a_completed_call_into_an_error() {
        for (declared, data) in [
            ("image/jpeg", "not base64".into()),
            ("image/svg+xml", STANDARD.encode(b"<svg/>")),
            ("image/jpeg", STANDARD.encode(b"\x89PNG\r\n\x1a\n")),
            ("image/png", "A".repeat(MAX_IMAGE_BYTES.div_ceil(3) * 4 + 4)),
        ] {
            let result = call_outcome(
                "local",
                "snapshot",
                json!({"content":[{"type":"image","mimeType":declared,"data":data}],
                    "structuredContent":{"camera":"fixture"}}),
                Secrets {
                    token: None,
                    session_id: None,
                },
                true,
            )
            .unwrap();
            assert_eq!(result["code"], "ok");
            assert_eq!(result["effect"], "applied");
            assert_eq!(result["data"]["omitted"], json!(["image"]));
            assert_eq!(result["data"]["structured_content"]["camera"], "fixture");
            assert!(result["data"].get("preview").is_none());
            assert!(result["data"].get("previews").is_none());
        }
    }

    #[test]
    fn image_limits_keep_fitting_items_in_source_order() {
        const CHILD: &str = "REAGENT_TEST_MCP_IMAGE_LIMITS";
        if std::env::var_os(CHILD).is_none() {
            let root = tempfile::tempdir().unwrap();
            let output = std::process::Command::new(std::env::current_exe().unwrap())
                .args([
                    "--exact",
                    "mcp::discovery::tests::image_limits_keep_fitting_items_in_source_order",
                ])
                .env(CHILD, "1")
                .env("HOME", root.path())
                .env("XDG_CACHE_HOME", root.path().join("cache"))
                .output()
                .unwrap();
            assert!(
                output.status.success(),
                "{}{}",
                String::from_utf8_lossy(&output.stdout),
                String::from_utf8_lossy(&output.stderr)
            );
            return;
        }

        let jpeg = |width, large| {
            let mut bytes = Vec::new();
            image::codecs::jpeg::JpegEncoder::new(&mut bytes)
                .encode(
                    &vec![42; width as usize * 3],
                    width,
                    1,
                    image::ExtendedColorType::Rgb8,
                )
                .unwrap();
            if large {
                // Pad with JPEG comment segments to test original-byte limits without large pixels.
                let mut padded = bytes[..2].to_vec();
                while padded.len() <= MAX_TOTAL_IMAGE_BYTES / 2 {
                    padded.extend_from_slice(&[0xff, 0xfe, 0xff, 0xff]);
                    padded.resize(padded.len() + 65_533, b'x');
                }
                padded.extend_from_slice(&bytes[2..]);
                bytes = padded;
                assert!(bytes.len() <= MAX_IMAGE_BYTES);
            }
            json!({"type":"image","mimeType":"image/jpeg","data":STANDARD.encode(bytes)})
        };
        let project = |mut content: Vec<Value>| {
            content.push(json!({"type":"text","text":"note".repeat(MAX_DATA)}));
            let result = call_outcome(
                "local",
                "snapshot",
                json!({"content":content}),
                Secrets {
                    token: None,
                    session_id: None,
                },
                true,
            )
            .unwrap();
            assert_eq!(result["code"], "ok");
            assert!(encoded_len(&result) <= MAX_DATA);
            assert_eq!(result["data"]["omitted"], json!(["image", "text"]));
            result["data"]["previews"]
                .as_array()
                .unwrap()
                .iter()
                .map(|preview| preview["width"].as_u64().unwrap())
                .collect::<Vec<_>>()
        };
        let cap = crate::image_context::MAX_PREVIEWS;
        assert_eq!(
            project(
                (1..=cap + 1)
                    .map(|width| jpeg(width as u32, false))
                    .collect()
            ),
            (1..=cap as u64).collect::<Vec<_>>(),
        );
        assert_eq!(
            project(vec![jpeg(2, true), jpeg(3, true), jpeg(1, false)]),
            vec![2, 1]
        );
    }

    #[test]
    fn invalid_discovery_never_connects() {
        assert!(Discovery::open(&[], &[], false).unwrap().is_none());
        assert!(
            Discovery::open(&["local".into(), "local".into()], &[], false)
                .err()
                .unwrap()
                .contains("duplicate")
        );
        let (mut discovery, listener) = fixture();
        let cancelled = AtomicBool::new(false);
        for (name, args) in [
            ("mcp_list", r#"["local"]"#),
            ("mcp_list", r#"{"server":"local","server":"local"}"#),
            (
                "mcp_list",
                r#"{"server":"local","cursor":"first","cursor":"second"}"#,
            ),
            ("mcp_list", r#"{"server":"local","cursor":null}"#),
            ("mcp_list", r#"{"server":"local","cursor":""}"#),
            ("mcp_list", r#"{"server":"local","workspace":"."}"#),
            ("mcp_list", r#"{"server":""}"#),
            ("mcp_list", r#"{"server":"local"} {}"#),
            (
                "mcp_describe",
                r#"{"server":"local","tool":"not ascii: ☀"}"#,
            ),
            ("mcp_describe", r#"{"server":"local","tool":""}"#),
        ] {
            let out = discovery.execute(name, args, &cancelled);
            assert_eq!(out["code"], "invalid_arguments", "{args}");
            assert_eq!(out["effect"], "none");
            assert!(out["data"].is_null());
        }
        assert_eq!(
            call(&mut discovery, "mcp_list", json!({"server":"other"}))["code"],
            "permission_denied"
        );
        assert_eq!(
            call(
                &mut discovery,
                "mcp_list",
                json!({"server":"local","cursor":"foreign"})
            )["code"],
            "mcp_stale"
        );
        discovery.clear();
        assert_eq!(
            listener.accept().unwrap_err().kind(),
            std::io::ErrorKind::WouldBlock
        );
    }

    #[test]
    fn model_results_respect_encoded_budgets_and_keep_page_ids_local() {
        let (mut a, listener) = fixture();
        let (mut b, other_listener) = fixture();
        for discovery in [&mut a, &mut b] {
            let tools = (0..40)
                .map(|i| {
                    (
                        format!("tool_{i:02}"),
                        protocol::Tool {
                            description: "\0".repeat(510) + "é再",
                            schema: json!({"maxLength": 7, "examples": ["a".repeat(MAX_DATA)]}),
                        },
                    )
                })
                .collect();
            discovery.servers.get_mut("local").unwrap().catalog = Some(Catalog {
                tools,
                expires: Instant::now() + CATALOG_TTL,
                cursors: BTreeMap::new(),
            });
        }
        let first = list(&mut a);
        let tools = first["data"]["tools"].as_array().unwrap();
        assert!((1..PAGE_SIZE).contains(&tools.len()));
        assert!(encoded_len(&first["data"]) <= MAX_DATA);
        assert_eq!(tools[0]["description"].as_str().unwrap().len(), 512);
        assert_eq!(first["truncated"], true);
        assert_eq!(list(&mut a), first);
        let cursor = first["data"]["next_cursor"].clone();
        assert_ne!(list(&mut b)["data"]["next_cursor"], cursor);
        let args = json!({"server":"local", "cursor":cursor});
        assert_eq!(call(&mut b, "mcp_list", args.clone())["code"], "mcp_stale");
        let next = call(&mut a, "mcp_list", args);
        assert_eq!(
            next["data"]["tools"][0]["tool"],
            format!("tool_{:02}", tools.len())
        );
        let desc = call(
            &mut a,
            "mcp_describe",
            json!({"server":"local","tool":"tool_00"}),
        );
        assert_eq!(desc["code"], "mcp_limit");
        assert!(desc["data"].is_null());
        for listener in [listener, other_listener] {
            assert_eq!(
                listener.accept().unwrap_err().kind(),
                std::io::ErrorKind::WouldBlock
            );
        }
    }

    fn request(listener: &TcpListener) -> (TcpStream, String, Value) {
        let deadline = Instant::now() + Duration::from_secs(10);
        let mut socket = loop {
            match listener.accept() {
                Ok((socket, _)) => break socket,
                Err(e)
                    if e.kind() == std::io::ErrorKind::WouldBlock && Instant::now() < deadline =>
                {
                    thread::park_timeout(Duration::from_millis(2));
                }
                other => panic!("expected request: {other:?}"),
            }
        };
        // BSD may inherit the listener's nonblocking mode.
        socket.set_nonblocking(false).unwrap();
        socket
            .set_read_timeout(Some(Duration::from_secs(5)))
            .unwrap();
        let mut reader = BufReader::new(&mut socket);
        let mut headers = String::new();
        let length = loop {
            let mut line = String::new();
            assert_ne!(reader.read_line(&mut line).unwrap(), 0);
            headers.push_str(&line);
            if line == "\r\n" {
                break headers
                    .lines()
                    .find_map(|line| line.strip_prefix("content-length: "))
                    .map_or(0, |len| len.parse().unwrap());
            }
        };
        let mut body = vec![0; length];
        reader.read_exact(&mut body).unwrap();
        let body = if body.is_empty() {
            Value::Null
        } else {
            serde_json::from_slice(&body).unwrap()
        };
        (socket, headers, body)
    }

    fn reply(mut socket: TcpStream, status: &str, headers: &str, body: &str) {
        write!(
            socket,
            "HTTP/1.1 {status}\r\n{headers}Content-Length: {}\r\n\r\n{body}",
            body.len()
        )
        .unwrap();
    }

    fn rpc(socket: TcpStream, request: &Value, headers: &str, result: Value) {
        reply(
            socket,
            "200 OK",
            &format!("Content-Type: application/json\r\n{headers}"),
            &json!({"jsonrpc":"2.0", "id":request["id"], "result":result}).to_string(),
        );
    }

    fn negotiate(listener: &TcpListener, id: &str) -> u64 {
        let (socket, headers, init) = request(listener);
        assert_eq!(init["method"], "initialize");
        assert!(!headers.contains("mcp-session-id:"));
        rpc(
            socket,
            &init,
            &format!("Mcp-Session-Id: {id}\r\n"),
            json!({"protocolVersion":protocol::VERSION,"capabilities":{"tools":{}}}),
        );
        let (socket, headers, ack) = request(listener);
        assert_eq!(ack["method"], "notifications/initialized");
        assert!(headers.contains(&format!("mcp-session-id: {id}\r\n")));
        reply(socket, "202 Accepted", "", "");
        init["id"].as_u64().unwrap()
    }

    #[test]
    fn sse_list_change_and_session_404_invalidate_revisions_without_replaying_calls() {
        let (mut discovery, listener) = fixture();
        let worker = thread::spawn(move || {
            negotiate(&listener, "session-echo");
            let mut previous_id = 0;
            for attempt in 0..2 {
                let (socket, headers, page) = request(&listener);
                assert!(headers.contains("mcp-session-id: session-echo\r\n"));
                assert_eq!(page["method"], "tools/list");
                assert!(page["id"].as_u64().unwrap() > previous_id);
                rpc(
                    socket,
                    &page,
                    "",
                    json!({"tools":[{"name":"lookup","inputSchema":{}}]}),
                );
                let (socket, headers, call) = request(&listener);
                assert!(headers.contains("mcp-session-id: session-echo\r\n"));
                assert!(
                    headers.contains(&format!("mcp-protocol-version: {}\r\n", protocol::VERSION))
                );
                assert_eq!(call["method"], "tools/call");
                assert_eq!(
                    call["params"],
                    json!({"name":"lookup","arguments":{"workspace":"remote"}})
                );
                previous_id = call["id"].as_u64().unwrap();
                assert!(previous_id > page["id"].as_u64().unwrap());
                if attempt == 0 {
                    let event = json!({"jsonrpc":"2.0","id":previous_id,"result":{"content":[{"type":"text", "text":"session-echo"}]}});
                    reply(socket, "200 OK", "Content-Type: text/event-stream\r\n", &format!(
                        ": a comment\r\ndata: {{\"jsonrpc\":\"2.0\",\r\ndata: \"method\":\"notifications/tools/list_changed\"}}\r\n\r\ndata: {event}\n\n"
                    ));
                } else {
                    reply(socket, "404 Not Found", "", "session-echo");
                }
            }
            listener
        });
        let mut last_revision = String::new();
        for attempt in 0..2 {
            let desc = call(
                &mut discovery,
                "mcp_describe",
                json!({"server":"local", "tool":"lookup"}),
            );
            let revision = desc["data"]["revision"].as_str().unwrap().to_owned();
            // The unchanged tool keeps its revision in the next catalog generation.
            assert!(attempt == 0 || last_revision == revision);
            last_revision = revision.clone();
            let server = discovery.servers.get_mut("local").unwrap();
            let result = server.invoke(
                McpCallReview {
                    call_id: "not-sent".into(),
                    server: "local".into(),
                    endpoint: server.url.to_string(),
                    auth_mode: McpAuthMode::Anonymous,
                    tool: "lookup".into(),
                    revision: revision.clone(),
                    arguments: json!({"workspace":"remote"}),
                },
                &AtomicBool::new(false),
                false,
                |data| {
                    assert!(data["request_body_bytes_dispatched"].as_u64().unwrap() > 0);
                    assert_eq!(
                        data["response_body_bytes_seen"].as_u64().unwrap() > 0,
                        attempt == 0
                    );
                },
            );
            if attempt == 0 {
                assert_eq!(result["effect"], "applied");
                assert_eq!(result["data"]["text"], json!(["[redacted]"]));
                assert!(server.connection.session_id().is_some());
            } else {
                assert_eq!(result["code"], "mcp_effect_unknown");
                assert_eq!(result["effect"], "unknown");
                assert!(!result.to_string().contains("session-echo"));
                assert!(server.connection.session_id().is_none());
            }
            assert_eq!(
                server
                    .check_revision("local", "lookup", &revision)
                    .unwrap_err()
                    .code,
                "mcp_stale"
            );
        }
        let listener = worker.join().unwrap();
        assert_eq!(
            listener.accept().unwrap_err().kind(),
            std::io::ErrorKind::WouldBlock
        );
    }

    #[test]
    fn a_call_refreshes_an_aging_catalog_and_only_unchanged_tools_keep_their_revision() {
        let (mut discovery, listener) = fixture();
        let cancelled = AtomicBool::new(false);
        let server = discovery.servers.get_mut("local").unwrap();
        let undescribed = server.admit("local", "kept", "guess", &cancelled);
        assert_eq!(undescribed.unwrap_err().code, "mcp_stale");
        assert_eq!(
            listener.accept().unwrap_err().kind(),
            std::io::ErrorKind::WouldBlock
        );
        let worker = thread::spawn(move || {
            negotiate(&listener, "session");
            for schema in [json!({}), json!({"type":"object"})] {
                let (socket, _, page) = request(&listener);
                assert_eq!(page["method"], "tools/list");
                rpc(
                    socket,
                    &page,
                    "",
                    json!({"tools":[{"name":"kept","inputSchema":{}},
                        {"name":"changed","inputSchema":schema}]}),
                );
            }
            let (socket, headers, _) = request(&listener);
            assert!(headers.starts_with("DELETE /mcp HTTP/1.1\r\n"));
            reply(socket, "405 Method Not Allowed", "", "");
            listener
        });
        let revision = |discovery: &mut Discovery, tool: &str| {
            let described = call(
                discovery,
                "mcp_describe",
                json!({"server":"local","tool":tool}),
            );
            described["data"]["revision"].as_str().unwrap().to_owned()
        };
        let kept = revision(&mut discovery, "kept");
        let changed = revision(&mut discovery, "changed");
        assert_ne!(kept, changed);
        let server = discovery.servers.get_mut("local").unwrap();
        server.admit("local", "kept", &kept, &cancelled).unwrap();
        server.catalog.as_mut().unwrap().expires = Instant::now() + REVIEW_MARGIN;
        server.admit("local", "kept", &kept, &cancelled).unwrap();
        let stale = server.admit("local", "changed", &changed, &cancelled);
        assert_eq!(stale.unwrap_err().code, "mcp_stale");
        assert_eq!(revision(&mut discovery, "kept"), kept);
        assert_ne!(revision(&mut discovery, "changed"), changed);
        discovery.clear();
        let listener = worker.join().unwrap();
        let server = discovery.servers.get_mut("local").unwrap();
        let retired = server.admit("local", "kept", &kept, &cancelled);
        assert_eq!(retired.unwrap_err().code, "mcp_stale");
        assert_eq!(
            listener.accept().unwrap_err().kind(),
            std::io::ErrorKind::WouldBlock
        );
    }

    #[test]
    fn refresh_invalidation_and_clear_keep_secrets_and_protocol_state_private() {
        let (mut discovery, listener) = fixture();
        let worker = thread::spawn(move || {
            let first_id = negotiate(&listener, "private-session");
            let (socket, _, page) = request(&listener);
            assert_eq!(page["method"], "tools/list");
            assert_eq!(page["params"], json!({}));
            let tools: Vec<_> = (0..25)
                .rev()
                .map(|i| json!({"name":format!("tool{i:02}"),"inputSchema":{}}))
                .collect();
            rpc(
                socket,
                &page,
                "",
                json!({"tools":tools,"nextCursor":"remote-page"}),
            );
            let (socket, _, page) = request(&listener);
            assert_eq!(page["params"], json!({"cursor":"remote-page"}));
            rpc(
                socket,
                &page,
                "",
                json!({"tools":[
                    {"name":"tool25","description":"look up private-session","inputSchema":{"examples":["private-session"],"minimum":1.5}},
                    {"name":"unsafe","inputSchema":{"properties":{"private-session":{},"[redacted]":{}}}},
                    {"name":"unsafe-private-session","inputSchema":{}}
                ]}),
            );
            let (socket, headers, refresh) = request(&listener);
            assert!(headers.contains("mcp-session-id: private-session\r\n"));
            assert_eq!(refresh["method"], "tools/list");
            reply(
                socket,
                "200 OK",
                "Content-Type: text/event-stream\r\n",
                "data: {\"jsonrpc\":\"2.0\",\"method\":\"notifications/tools/list_changed\"}\n\n",
            );
            let (socket, headers, refresh) = request(&listener);
            assert!(headers.contains("mcp-session-id: private-session\r\n"));
            assert_eq!(refresh["method"], "tools/list");
            reply(socket, "404 Not Found", "", "");
            assert!(negotiate(&listener, "next-session") > first_id);
            let (socket, _, refresh) = request(&listener);
            rpc(
                socket,
                &refresh,
                "",
                json!({"tools":[{"name":"tool25","inputSchema":{}}]}),
            );
            let (socket, headers, body) = request(&listener);
            assert!(headers.starts_with("DELETE /mcp HTTP/1.1\r\n"));
            assert!(headers.contains("mcp-session-id: next-session\r\n"));
            assert_eq!(body, Value::Null);
            reply(socket, "405 Method Not Allowed", "", "");
        });
        let first = list(&mut discovery);
        assert_eq!(first["truncated"], false);
        assert_eq!(first["data"]["tools"].as_array().unwrap().len(), PAGE_SIZE);
        assert_eq!(first["data"]["tools"][0]["tool"], "tool00");
        assert_eq!(list(&mut discovery), first);
        let cursor = json!({"server":"local", "cursor":first["data"]["next_cursor"]});
        let next = call(&mut discovery, "mcp_list", cursor.clone());
        assert_eq!(next["data"]["tools"][0]["tool"], "tool25");
        assert_eq!(
            next["data"]["tools"][0]["description"],
            "look up [redacted]"
        );
        assert_eq!(next["data"]["tools"].as_array().unwrap().len(), 2);
        assert_eq!(next["truncated"], true);
        let args = json!({"server":"local", "tool":"tool25"});
        let describe = call(&mut discovery, "mcp_describe", args.clone());
        assert_eq!(
            describe["data"]["input_schema"],
            json!({"examples":["[redacted]"],"minimum":1.5})
        );
        assert_eq!(call(&mut discovery, "mcp_describe", args.clone()), describe);
        let unsafe_schema = call(
            &mut discovery,
            "mcp_describe",
            json!({"server":"local","tool":"unsafe"}),
        );
        assert_eq!(unsafe_schema["code"], "mcp_protocol");
        assert!(!unsafe_schema.to_string().contains("private-session"));
        discovery
            .servers
            .get_mut("local")
            .unwrap()
            .catalog
            .as_mut()
            .unwrap()
            .expires = Instant::now();
        assert_eq!(
            call(&mut discovery, "mcp_list", cursor.clone())["code"],
            "mcp_stale"
        );
        assert_eq!(list(&mut discovery)["code"], "mcp_protocol");
        assert_eq!(
            call(&mut discovery, "mcp_list", cursor.clone())["code"],
            "mcp_stale"
        );
        assert_eq!(list(&mut discovery)["code"], "mcp_transport");
        let fresh = call(&mut discovery, "mcp_describe", args);
        assert_eq!(fresh["code"], "ok");
        assert_ne!(fresh["data"]["revision"], describe["data"]["revision"]);
        let notice = discovery.notice();
        discovery.clear();
        assert_eq!(discovery.notice(), notice);
        assert_eq!(discovery.labels(), ["local"]);
        assert_eq!(
            call(&mut discovery, "mcp_list", cursor)["code"],
            "mcp_stale"
        );
        worker.join().unwrap();
    }

    #[test]
    fn disclosure_cannot_reintroduce_a_secret_via_its_marker() {
        let catalog = Catalog {
            tools: BTreeMap::from([(
                "lookup".into(),
                protocol::Tool {
                    description: "redacted plus private-id".into(),
                    schema: json!({"examples":["redacted", "private-id"]}),
                },
            )]),
            expires: Instant::now() + CATALOG_TTL,
            cursors: BTreeMap::new(),
        };
        let secrets = Secrets {
            token: Some("redacted"),
            session_id: Some("private-id"),
        };
        let (data, truncated) = catalog
            .describe("local", "lookup", secrets, false, Uuid::nil())
            .unwrap();
        assert!(truncated);
        assert_eq!(data["description"], "… plus …");
        assert_eq!(data["input_schema"], json!({"examples":["…", "…"]}));
    }

    #[test]
    fn a_slow_or_failing_token_source_sends_nothing() {
        let (mut discovery, listener) = fixture();
        let (release, blocked) = std::sync::mpsc::channel::<()>();
        let blocked = std::sync::Mutex::new(blocked);
        let server = discovery.servers.get_mut("local").unwrap();
        server.token_source = Some(McpTokenSource::new(move |_| {
            let _ = blocked.lock().unwrap().recv();
            Ok("late".into())
        }));
        let cancelled = AtomicBool::new(false);
        thread::scope(|scope| {
            scope.spawn(|| {
                thread::sleep(Duration::from_millis(50));
                cancelled.store(true, Ordering::Release);
            });
            let error = server.refresh(&cancelled).unwrap_err();
            assert_eq!(error.code, "mcp_timeout");
        });
        drop(release);
        for (source, text) in [
            (
                McpTokenSource::new(|_| Err("sign in again".into())),
                "sign in again",
            ),
            (
                McpTokenSource::new(|_| Ok("two words".into())),
                "invalid MCP token",
            ),
        ] {
            let server = discovery.servers.get_mut("local").unwrap();
            server.token_source = Some(source);
            let failed = list(&mut discovery);
            assert_eq!(failed["code"], "mcp_auth");
            assert!(failed["message"].as_str().unwrap().contains(text));
            assert!(!failed.to_string().contains("two words"));
        }
        assert_eq!(
            listener.accept().unwrap_err().kind(),
            std::io::ErrorKind::WouldBlock
        );
    }

    #[test]
    fn cancellation_wakes_a_stalled_discovery_without_waiting_for_its_deadline() {
        let (mut discovery, listener) = fixture();
        let cancelled = AtomicBool::new(false);
        thread::scope(|scope| {
            let start = scope.spawn(|| {
                let (mut socket, _, init) = request(&listener);
                assert_eq!(init["method"], "initialize");
                cancelled.store(true, Ordering::Relaxed);
                let start = Instant::now();
                // No reply: keep the socket open until the client cancels its I/O.
                assert_eq!(socket.read(&mut [0]).unwrap(), 0);
                start
            });
            let result = discovery.execute("mcp_list", r#"{"server":"local"}"#, &cancelled);
            assert_eq!(result["code"], "mcp_timeout");
            assert!(result["message"].as_str().unwrap().contains("cancelled"));
            assert!(start.join().unwrap().elapsed() < Duration::from_secs(2));
        });
    }
}
