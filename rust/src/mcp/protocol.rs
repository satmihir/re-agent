use super::http::{Http, Reply};
use super::Error;
use bytes::Bytes;
use http_body_util::BodyExt;
use hyper::header::{HeaderMap, HeaderValue, CONTENT_TYPE};
use hyper::{Method, StatusCode};
use serde::de::{self, MapAccess, SeqAccess, Visitor};
use serde::{Deserialize, Deserializer};
use serde_json::{json, Value};
use std::collections::{BTreeMap, HashSet};
use std::time::Duration;

/// The only supported MCP protocol revision.
pub(super) const VERSION: &str = "2025-11-25";
const SESSION_HEADER: &str = "mcp-session-id";
const MAX_DISCOVERY_BYTES: usize = 2 * 1024 * 1024;
const MAX_CALL_BYTES: usize = 1024 * 1024;
// Leave room for the 8 MiB decoded image budget in base64 plus the JSON-RPC envelope.
const MAX_IMAGE_CALL_BYTES: usize = 12 * 1024 * 1024;
const MAX_EVENTS: usize = 1024;
const MAX_DEPTH: usize = 64;
const MAX_PAGES: usize = 32;
const MAX_TOOLS: usize = 1000;

const DISCOVERY_TIMEOUT: Duration = Duration::from_secs(15);
const CALL_TIMEOUT: Duration = Duration::from_secs(60);
/// Overall budget for best-effort DELETEs.
pub(super) const CLEANUP_TIMEOUT: Duration = Duration::from_secs(1);

/// Original metadata from one tool in the complete catalog.
pub(super) struct Tool {
    pub(super) description: String,
    pub(super) schema: Value,
}

/// Complete tool catalog keyed by exact remote name.
pub(super) type Tools = BTreeMap<String, Tool>;

/// Per-endpoint protocol state; a catalog refresh does not renegotiate a live session.
#[derive(Default)]
pub(super) struct Connection {
    session: Option<HeaderValue>,
    negotiated: bool,
    initialized: bool,
    next_id: u64,
}

impl Connection {
    /// Reads the current ID for exact-match redaction, not for publication.
    pub(super) fn session_id(&self) -> Option<&str> {
        self.session.as_ref()?.to_str().ok()
    }

    /// Drops local session state and hands back the ID if it can be closed.
    pub(super) fn retire(&mut self) -> Option<HeaderValue> {
        self.initialized = false;
        let negotiated = std::mem::take(&mut self.negotiated);
        self.session.take().filter(|_| negotiated)
    }
}

/// Best-effort termination of a negotiated session owned by this endpoint.
pub(super) async fn delete(http: &Http, session: HeaderValue) {
    let _ = tokio::time::timeout(
        CLEANUP_TIMEOUT,
        http.send(Method::DELETE, Some(VERSION), Some(&session), None, None),
    )
    .await;
}

/// Discovers a complete catalog and closes the standalone inspection session.
pub(super) async fn inspect(http: &Http) -> Result<(Tools, Option<HeaderValue>), Error> {
    let mut connection = Connection::default();
    let result = discover(http, &mut connection).await;
    let session = connection.session.clone();
    if let Some(id) = connection.retire() {
        delete(http, id).await;
    }
    result.map(|tools| (tools, session))
}

/// Fetches all pages under one size and time budget; retains negotiated state across refreshes.
pub(super) async fn discover(http: &Http, connection: &mut Connection) -> Result<Tools, Error> {
    let mut exchange = Exchange {
        http,
        connection,
        bytes_left: MAX_DISCOVERY_BYTES,
        events_left: MAX_EVENTS,
        call: None,
    };
    tokio::time::timeout(DISCOVERY_TIMEOUT, exchange.catalog())
        .await
        .unwrap_or_else(|_| {
            Err(Error::new(
                "mcp_timeout",
                "MCP discovery timed out after 15 seconds",
            ))
        })
}

/// Tracks observations even when cancellation drops the request future.
#[derive(Default)]
pub(super) struct CallState {
    /// Body size once the call was handed to HTTP, not proof of delivery.
    pub(super) dispatched_body_bytes: Option<usize>,
    /// Response body bytes observed before completion, error, or cancellation.
    pub(super) response_bytes_seen: usize,
    /// Whether the catalog expired on the wire during the call.
    pub(super) catalog_invalidated: bool,
    /// Whether HTTP 401 answered the call itself, so the server did not apply it.
    pub(super) unauthorized: bool,
}

/// Sends exactly one tool request on the existing logical session, without initializing it.
pub(super) async fn invoke(
    http: &Http,
    connection: &mut Connection,
    state: &mut CallState,
    name: &str,
    arguments: Value,
    image_results: bool,
) -> Result<Value, Error> {
    if !connection.initialized {
        return Err("MCP session is not initialized; discover again".into());
    }
    let mut exchange = Exchange {
        http,
        connection,
        bytes_left: if image_results {
            MAX_IMAGE_CALL_BYTES
        } else {
            MAX_CALL_BYTES
        },
        events_left: MAX_EVENTS,
        call: Some(state),
    };
    tokio::time::timeout(
        CALL_TIMEOUT,
        exchange.request("tools/call", json!({"name": name, "arguments": arguments})),
    )
    .await
    .unwrap_or_else(|_| {
        Err(Error::new(
            "mcp_timeout",
            "MCP call timed out after 60 seconds",
        ))
    })
}

/// Validates the exact, case-sensitive MCP tool names we can publish.
pub(super) fn valid_name(name: &str) -> bool {
    (1..=128).contains(&name.len())
        && name
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"_.-".contains(&b))
}

struct Exchange<'a> {
    http: &'a Http,
    connection: &'a mut Connection,
    bytes_left: usize,
    events_left: usize,
    call: Option<&'a mut CallState>,
}

impl Exchange<'_> {
    async fn initialize(&mut self) -> Result<(), Error> {
        // A previous interrupted handshake is not ready for tools/list.
        if let Some(id) = self.connection.retire() {
            delete(self.http, id).await;
        }
        let init = self
            .request(
                "initialize",
                json!({
                    "protocolVersion": VERSION,
                    "capabilities": {},
                    "clientInfo": {"name": "reagent", "version": env!("CARGO_PKG_VERSION")},
                }),
            )
            .await?;
        if init.get("protocolVersion").and_then(Value::as_str) != Some(VERSION) {
            return Err(Error::new(
                "mcp_protocol",
                format!("MCP server did not negotiate protocol version {VERSION}"),
            ));
        }
        self.connection.negotiated = true;
        if !init["capabilities"]["tools"].is_object() {
            return Err("MCP server did not advertise the tools capability".into());
        }
        self.ack(json!({"jsonrpc": "2.0", "method": "notifications/initialized"}))
            .await?;
        self.connection.initialized = true;
        Ok(())
    }

    async fn catalog(&mut self) -> Result<Tools, Error> {
        if !self.connection.initialized {
            self.initialize().await?;
        }
        let mut catalog = BTreeMap::new();
        let mut seen_cursors = HashSet::new();
        let mut params = json!({});
        for _ in 0..MAX_PAGES {
            let mut page = self.request("tools/list", params).await?;
            let tools = page
                .get_mut("tools")
                .and_then(|tools| tools.as_array_mut())
                .ok_or("MCP tools/list result has no tools array")?;
            if catalog.len() + tools.len() > MAX_TOOLS {
                return Err(Error::new(
                    "mcp_limit",
                    "MCP discovery tool limit exceeded (1000 tools)",
                ));
            }
            for tool in tools {
                let name = tool["name"]
                    .as_str()
                    .filter(|name| valid_name(name))
                    .ok_or("MCP catalog contains an invalid tool name")?
                    .to_owned();
                if !tool["inputSchema"].is_object() {
                    return Err("MCP tool inputSchema must be an object".into());
                }
                let description = match tool.get("description") {
                    None => "",
                    Some(value) => value
                        .as_str()
                        .ok_or("MCP tool description must be a string")?,
                };
                if catalog
                    .insert(
                        name,
                        Tool {
                            description: description.to_owned(),
                            schema: tool["inputSchema"].take(),
                        },
                    )
                    .is_some()
                {
                    return Err("MCP catalog contains duplicate tool names".into());
                }
            }
            let Some(cursor) = page.get("nextCursor") else {
                return Ok(catalog);
            };
            let cursor = cursor
                .as_str()
                .ok_or("MCP tools/list cursor must be a string")?;
            if !seen_cursors.insert(cursor.to_owned()) {
                return Err("MCP tools/list cursor cycle".into());
            }
            params = json!({"cursor": cursor});
        }
        Err(Error::new(
            "mcp_limit",
            "MCP discovery page limit exceeded (32 pages)",
        ))
    }

    async fn post(&mut self, body: Value, initialize: bool, request: bool) -> Result<Reply, Error> {
        let dispatched_body_bytes = self
            .call
            .as_deref_mut()
            .filter(|_| request)
            .map(|state| &mut state.dispatched_body_bytes);
        let reply = self
            .http
            .send(
                Method::POST,
                self.connection.negotiated.then_some(VERSION),
                self.connection.session.as_ref(),
                Some(body),
                dispatched_body_bytes,
            )
            .await?;
        match reply.response.status() {
            StatusCode::OK | StatusCode::ACCEPTED => {}
            StatusCode::UNAUTHORIZED => {
                // A refused reply to a server's ping says nothing about the call in progress.
                if let Some(state) = self.call.as_deref_mut().filter(|_| request) {
                    state.unauthorized = true;
                }
                return Err(Error::new(
                    "mcp_unauthorized",
                    "MCP authentication failed (HTTP 401); check the configured credential",
                ));
            }
            StatusCode::FORBIDDEN => {
                return Err(Error::new(
                    "mcp_auth",
                    "MCP access denied (HTTP 403); check the configured credential and permissions",
                ));
            }
            StatusCode::NOT_FOUND if self.connection.session.is_some() || self.call.is_some() => {
                self.connection.retire();
                if let Some(state) = self.call.as_deref_mut() {
                    state.catalog_invalidated = true;
                }
                return Err(Error::new(
                    "mcp_transport",
                    "MCP session no longer exists (HTTP 404); discover again to reconnect",
                ));
            }
            status => {
                return Err(Error::new(
                    "mcp_transport",
                    format!("MCP endpoint returned HTTP {}", status.as_u16()),
                ))
            }
        }
        if initialize && reply.response.status() == StatusCode::OK {
            let mut values = reply.response.headers().get_all(SESSION_HEADER).iter();
            if let Some(value) = values.next() {
                let bytes = value.as_bytes();
                if values.next().is_some()
                    || !(1..=256).contains(&bytes.len())
                    || !bytes.iter().all(|byte| (0x21..=0x7e).contains(byte))
                {
                    return Err("MCP server sent an invalid session ID".into());
                }
                let mut session = value.clone();
                session.set_sensitive(true);
                self.connection.session = Some(session);
            }
        }
        Ok(reply)
    }

    async fn data(&mut self, reply: &mut Reply) -> Result<Option<Bytes>, Error> {
        while let Some(frame) = reply.response.body_mut().frame().await {
            let frame = frame
                .map_err(|_| Error::new("mcp_transport", "MCP response body could not be read"))?;
            if let Ok(data) = frame.into_data() {
                if let Some(state) = self.call.as_deref_mut() {
                    state.response_bytes_seen += data.len();
                }
                self.bytes_left = self.bytes_left.checked_sub(data.len()).ok_or_else(|| {
                    let message = if self.call.is_some() {
                        "MCP call response limit exceeded"
                    } else {
                        "MCP discovery response limit exceeded (2 MiB)"
                    };
                    Error::new("mcp_limit", message)
                })?;
                if !data.is_empty() {
                    return Ok(Some(data));
                }
            }
        }
        Ok(None)
    }

    async fn ack(&mut self, body: Value) -> Result<(), Error> {
        let mut reply = self.post(body, false, false).await?;
        if reply.response.status() != StatusCode::ACCEPTED || self.data(&mut reply).await?.is_some()
        {
            return Err("MCP notifications and replies require an empty HTTP 202 response".into());
        }
        Ok(())
    }

    async fn request(&mut self, method: &str, params: Value) -> Result<Value, Error> {
        self.connection.next_id += 1;
        let id = self.connection.next_id;
        let initialize = method == "initialize";
        let mut reply = self
            .post(
                json!({"jsonrpc": "2.0", "id": id, "method": method, "params": params}),
                initialize,
                true,
            )
            .await?;
        if reply.response.status() != StatusCode::OK {
            return Err("MCP request requires an HTTP 200 result, not HTTP 202".into());
        }
        if !is_sse(reply.response.headers())? {
            let mut body = Vec::new();
            while let Some(data) = self.data(&mut reply).await? {
                body.extend_from_slice(&data);
            }
            return result(
                parse_json(&body)?,
                id,
                self.http.token(),
                self.connection.session_id(),
            );
        }

        let mut sse = Sse::default();
        while let Some(data) = self.data(&mut reply).await? {
            for &byte in data.as_ref() {
                let Some(event) = sse.push(byte) else {
                    continue;
                };
                self.events_left = self
                    .events_left
                    .checked_sub(1)
                    .ok_or_else(|| Error::new("mcp_limit", "MCP SSE event limit exceeded"))?;
                if event.is_empty() {
                    // A priming event may consist of an ID and empty data.
                    continue;
                }
                let message = parse_json(&event)?;
                let Some(method) = message.get("method") else {
                    return result(message, id, self.http.token(), self.connection.session_id());
                };
                if message["jsonrpc"].as_str() != Some("2.0")
                    || message.get("result").is_some()
                    || message.get("error").is_some()
                {
                    return Err("MCP SSE event is not a valid JSON-RPC message".into());
                }
                let method = method
                    .as_str()
                    .ok_or("MCP JSON-RPC method must be a string")?;
                if let Some(request_id) = message.get("id") {
                    if !request_id.is_string() && !request_id.is_i64() && !request_id.is_u64() {
                        return Err("MCP server sent an invalid JSON-RPC request ID".into());
                    }
                    let answer = if method == "ping" {
                        json!({"jsonrpc": "2.0", "id": request_id, "result": {}})
                    } else {
                        json!({"jsonrpc": "2.0", "id": request_id,
                            "error": {"code": -32601, "message": "Method not found"}})
                    };
                    self.ack(answer).await?;
                } else if !initialize && method == "notifications/tools/list_changed" {
                    if let Some(state) = self.call.as_deref_mut() {
                        state.catalog_invalidated = true;
                    } else {
                        return Err("MCP tool list changed during discovery; discover again".into());
                    }
                }
            }
        }
        Err("MCP event stream ended before a complete JSON-RPC response".into())
    }
}

fn is_sse(headers: &HeaderMap) -> Result<bool, Error> {
    let mut values = headers.get_all(CONTENT_TYPE).iter();
    if let Some(value) = values.next().filter(|_| values.next().is_none()) {
        if let Some(media) = value
            .to_str()
            .ok()
            .and_then(|value| value.split(';').next())
        {
            let media = media.trim();
            if media.eq_ignore_ascii_case("application/json") {
                return Ok(false);
            }
            if media.eq_ignore_ascii_case("text/event-stream") {
                return Ok(true);
            }
        }
    }
    Err("MCP result requires Content-Type application/json or text/event-stream".into())
}

/// Parses JSON under the shared depth limit without losing duplicate object keys.
pub(super) fn parse_json(bytes: &[u8]) -> Result<Value, Error> {
    let (mut depth, mut quoted, mut escaped) = (0usize, false, false);
    for &byte in bytes {
        if quoted {
            if escaped {
                escaped = false;
            } else if byte == b'\\' {
                escaped = true;
            } else if byte == b'"' {
                quoted = false;
            }
        } else {
            match byte {
                b'"' => quoted = true,
                b'{' | b'[' => {
                    depth += 1;
                    if depth > MAX_DEPTH {
                        return Err(Error::new(
                            "mcp_limit",
                            "MCP JSON depth limit exceeded (64)",
                        ));
                    }
                }
                b'}' | b']' => depth = depth.saturating_sub(1),
                _ => {}
            }
        }
    }
    serde_json::from_slice::<UniqueValue>(bytes)
        .map(|value| value.0)
        .map_err(|_| "MCP response contains invalid JSON or duplicate keys".into())
}

// Deserializing to Value alone would silently discard competing definitions in a schema.
struct UniqueValue(Value);

impl<'de> Deserialize<'de> for UniqueValue {
    fn deserialize<D: Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        struct UniqueVisitor;
        impl<'de> Visitor<'de> for UniqueVisitor {
            type Value = Value;

            fn expecting(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                f.write_str("JSON without duplicate object keys")
            }

            fn visit_map<M: MapAccess<'de>>(self, mut map: M) -> Result<Value, M::Error> {
                let mut fields = serde_json::Map::new();
                while let Some((key, UniqueValue(value))) = map.next_entry()? {
                    if fields.insert(key, value).is_some() {
                        return Err(de::Error::custom("duplicate object key"));
                    }
                }
                Ok(Value::Object(fields))
            }

            fn visit_seq<S: SeqAccess<'de>>(self, mut seq: S) -> Result<Value, S::Error> {
                let mut items = Vec::new();
                while let Some(UniqueValue(value)) = seq.next_element()? {
                    items.push(value);
                }
                Ok(Value::Array(items))
            }

            fn visit_bool<E: de::Error>(self, value: bool) -> Result<Value, E> {
                Ok(value.into())
            }
            fn visit_i64<E: de::Error>(self, value: i64) -> Result<Value, E> {
                Ok(value.into())
            }
            fn visit_u64<E: de::Error>(self, value: u64) -> Result<Value, E> {
                Ok(value.into())
            }
            fn visit_f64<E: de::Error>(self, value: f64) -> Result<Value, E> {
                Ok(value.into())
            }
            fn visit_str<E: de::Error>(self, value: &str) -> Result<Value, E> {
                Ok(value.into())
            }
            fn visit_unit<E: de::Error>(self) -> Result<Value, E> {
                Ok(Value::Null)
            }
        }
        d.deserialize_any(UniqueVisitor).map(Self)
    }
}

fn result(
    mut message: Value,
    id: u64,
    token: Option<&str>,
    session_id: Option<&str>,
) -> Result<Value, Error> {
    if message["jsonrpc"].as_str() != Some("2.0") || message.get("method").is_some() {
        return Err("MCP response is not a valid JSON-RPC result".into());
    }
    if message["id"].as_u64() != Some(id) {
        return Err("MCP JSON-RPC response ID did not match the request".into());
    }
    match (message.get("result"), message.get("error")) {
        (Some(value), None) if value.is_object() => Ok(message["result"].take()),
        (None, Some(error)) if error["message"].is_string() => {
            let code = error["code"]
                .as_i64()
                .ok_or("MCP JSON-RPC error code must be an integer")?;
            let display = code.to_string();
            if [token, session_id]
                .into_iter()
                .flatten()
                .any(|secret| display.contains(secret))
            {
                return Err("MCP server returned a JSON-RPC error (code redacted)".into());
            }
            Err(Error {
                rpc_code: Some(code),
                ..Error::new(
                    "mcp_protocol",
                    format!("MCP server returned JSON-RPC error {code}"),
                )
            })
        }
        _ => Err("MCP JSON-RPC response must contain a valid result or error".into()),
    }
}

#[derive(Default)]
struct Sse {
    line: Vec<u8>,
    data: Vec<u8>,
    skip_lf: bool,
    seen_line: bool,
}

impl Sse {
    fn push(&mut self, byte: u8) -> Option<Vec<u8>> {
        if std::mem::take(&mut self.skip_lf) && byte == b'\n' {
            return None;
        }
        if byte != b'\r' && byte != b'\n' {
            self.line.push(byte);
            return None;
        }
        self.skip_lf = byte == b'\r';
        let mut line = self.line.as_slice();
        if !std::mem::replace(&mut self.seen_line, true) {
            line = line.strip_prefix(b"\xef\xbb\xbf").unwrap_or(line);
        }
        let event = if line.is_empty() {
            self.data.pop().map(|_| std::mem::take(&mut self.data))
        } else {
            let field = line
                .strip_prefix(b"data:")
                .or_else(|| (line == b"data").then_some(&b""[..]));
            if let Some(field) = field {
                self.data
                    .extend_from_slice(field.strip_prefix(b" ").unwrap_or(field));
                self.data.push(b'\n');
            }
            None
        };
        self.line.clear();
        event
    }
}
