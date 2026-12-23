use crate::session_api::{McpHostServer, McpTokenSource};
use reqwest::Url;
use serde::de::{MapAccess, Visitor};
use serde::{Deserialize, Deserializer};
use std::collections::BTreeMap;
use std::fmt::{self, Write};
use std::fs::OpenOptions;
use std::io::Read;
use std::marker::PhantomData;
use std::net::IpAddr;
use std::os::unix::fs::OpenOptionsExt;
use std::path::Path;

mod discovery;
mod http;
mod protocol;

pub(crate) use discovery::Discovery;

#[derive(Debug)]
struct Error {
    code: &'static str,
    message: String,
    rpc_code: Option<i64>,
}

impl Error {
    fn new(code: &'static str, message: impl Into<String>) -> Self {
        Self {
            code,
            message: message.into(),
            rpc_code: None,
        }
    }
}

impl From<&str> for Error {
    fn from(message: &str) -> Self {
        Self::new("mcp_protocol", message)
    }
}

fn with_runtime<T: Send>(
    work: impl FnOnce(&tokio::runtime::Runtime) -> T + Send,
) -> Result<T, Error> {
    let unavailable = || Error::new("mcp_transport", "cannot start MCP HTTP runtime");
    let run = move || {
        let runtime = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .map_err(|_| unavailable())?;
        let output = work(&runtime);
        // A resolver running in the blocking pool must not outlive the caller's deadline visibly.
        runtime.shutdown_background();
        Ok(output)
    };
    if tokio::runtime::Handle::try_current().is_err() {
        return run();
    }
    // Embedded hosts may call a synchronous Session method from a Tokio context.
    std::thread::scope(|scope| {
        std::thread::Builder::new()
            .spawn_scoped(scope, run)
            .map_err(|_| unavailable())?
            .join()
            .map_err(|_| Error::new("mcp_transport", "MCP HTTP runtime stopped unexpectedly"))?
    })
}

const MAX_LOCAL_FILE_BYTES: usize = 1024 * 1024;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Config {
    #[serde(deserialize_with = "unique_servers")]
    servers: BTreeMap<String, Server>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Server {
    url: String,
    #[serde(default, deserialize_with = "present_string")]
    ca_file: Option<String>,
    #[serde(default, deserialize_with = "present_string")]
    bearer_env: Option<String>,
    #[serde(default)]
    read_only_tools: Vec<String>,
    #[serde(default, deserialize_with = "present_string")]
    description: Option<String>,
    /// The only tools offered to the model, when the embedding host chose them.
    #[serde(skip)]
    tools: Option<Vec<String>>,
    #[serde(skip)]
    token: Option<McpTokenSource>,
}

impl From<McpHostServer> for Server {
    fn from(host: McpHostServer) -> Self {
        Self {
            url: host.url,
            ca_file: None,
            bearer_env: None,
            read_only_tools: host.read_only_tools,
            description: host.description,
            tools: host.tools,
            token: host.token,
        }
    }
}

fn present_string<'de, D: Deserializer<'de>>(d: D) -> Result<Option<String>, D::Error> {
    String::deserialize(d).map(Some)
}

// Derived structs also accept positional arrays; the file format only accepts objects.
struct Object<T>(T);

impl<'de, T: Deserialize<'de>> Deserialize<'de> for Object<T> {
    fn deserialize<D: Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        struct ObjectVisitor<T>(PhantomData<T>);
        impl<'de, T: Deserialize<'de>> Visitor<'de> for ObjectVisitor<T> {
            type Value = Object<T>;

            fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                f.write_str("a JSON object")
            }

            fn visit_map<M: MapAccess<'de>>(self, map: M) -> Result<Self::Value, M::Error> {
                T::deserialize(serde::de::value::MapAccessDeserializer::new(map)).map(Object)
            }
        }
        d.deserialize_map(ObjectVisitor(PhantomData))
    }
}

fn unique_servers<'de, D: Deserializer<'de>>(d: D) -> Result<BTreeMap<String, Server>, D::Error> {
    struct Servers;
    impl<'de> Visitor<'de> for Servers {
        type Value = BTreeMap<String, Server>;

        fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
            f.write_str("an object with unique server aliases")
        }

        fn visit_map<M: MapAccess<'de>>(self, mut map: M) -> Result<Self::Value, M::Error> {
            let mut servers = BTreeMap::new();
            while let Some((alias, Object(server))) = map.next_entry()? {
                if servers.insert(alias, server).is_some() {
                    return Err(serde::de::Error::custom("duplicate server alias"));
                }
            }
            Ok(servers)
        }
    }
    d.deserialize_map(Servers)
}

fn endpoint(raw: &str) -> Result<Url, &'static str> {
    const INVALID: &str = "expected an absolute HTTP(S) URL without userinfo, query, or fragment";
    if raw
        .chars()
        .any(|c| c.is_whitespace() || c.is_control() || matches!(c, '\\' | '?' | '#'))
    {
        return Err(INVALID);
    }
    let (scheme, suffix) = raw.split_once("://").ok_or(INVALID)?;
    if !scheme.eq_ignore_ascii_case("http") && !scheme.eq_ignore_ascii_case("https") {
        return Err(INVALID);
    }
    let authority = suffix.split('/').next().unwrap_or_default();
    if authority.is_empty() || authority.contains(['@', '%', '*']) || authority.ends_with(':') {
        return Err(INVALID);
    }
    let url = Url::parse(raw).map_err(|_| INVALID)?;
    if !matches!(url.scheme(), "http" | "https") || url.port_or_known_default() == Some(0) {
        return Err(INVALID);
    }
    let host = url.host_str().ok_or(INVALID)?;
    let raw_host = if let Some((literal, _)) = authority.split_once(']') {
        &authority[..literal.len() + 1]
    } else {
        authority.split(':').next().ok_or(INVALID)?
    };
    // The parser normalizes legacy IPv4 spellings before exposing the host.
    let loopback = match host.trim_matches(['[', ']']).parse::<IpAddr>() {
        Ok(IpAddr::V4(ip)) => {
            if raw_host != host || !address_allowed(ip.into()) {
                return Err("noncanonical or prohibited IPv4 address");
            }
            ip.is_loopback()
        }
        Ok(IpAddr::V6(ip)) => {
            if !address_allowed(ip.into()) {
                return Err("prohibited IPv6 address");
            }
            raw_host == "[::1]"
        }
        Err(_) => {
            if !host
                .strip_suffix('.')
                .unwrap_or(host)
                .split('.')
                .all(|label| {
                    !label.is_empty()
                        && label
                            .bytes()
                            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_'))
                })
            {
                return Err(INVALID);
            }
            host == "localhost" && raw_host.eq_ignore_ascii_case("localhost")
        }
    };
    if url.scheme() == "http" && !loopback {
        return Err("HTTPS is required except for literal loopback endpoints");
    }
    Ok(url)
}

fn address_allowed(ip: IpAddr) -> bool {
    !ip.is_unspecified()
        && !ip.is_multicast()
        && match ip {
            IpAddr::V4(ip) => !ip.is_link_local() && !ip.is_broadcast(),
            IpAddr::V6(ip) => !ip.is_unicast_link_local() && ip.to_ipv4_mapped().is_none(),
        }
}

impl Server {
    fn validated(&self) -> Result<(Url, &'static str, &'static str), &'static str> {
        let url = endpoint(&self.url)?;
        let mut names = std::collections::BTreeSet::new();
        for name in &self.read_only_tools {
            if !protocol::valid_name(name) || !names.insert(name) {
                return Err("read_only_tools requires unique, exact MCP tool names");
            }
        }
        if self
            .tools
            .iter()
            .flatten()
            .any(|name| !protocol::valid_name(name))
        {
            return Err("tools requires exact MCP tool names");
        }
        if self.token.is_some() && url.scheme() != "https" {
            return Err("a token requires HTTPS");
        }
        if self.description.as_ref().is_some_and(|text| {
            text.trim().is_empty() || text.len() > 200 || text.chars().any(char::is_control)
        }) {
            return Err("description must be one nonblank line of at most 200 bytes");
        }
        let https = url.scheme() == "https";
        let tls = match &self.ca_file {
            Some(_) if !https => return Err("ca_file requires HTTPS"),
            Some(path) if !Path::new(path).is_absolute() || path.contains('\0') => {
                return Err("ca_file must be an absolute path");
            }
            Some(_) => "custom-ca",
            None if https => "native",
            None => "none",
        };
        let auth = match &self.bearer_env {
            Some(_) if !https => return Err("bearer_env requires HTTPS"),
            Some(name) => {
                let mut bytes = name.bytes();
                if !bytes
                    .next()
                    .is_some_and(|b| b.is_ascii_alphabetic() || b == b'_')
                    || !bytes.all(|b| b.is_ascii_alphanumeric() || b == b'_')
                {
                    return Err("bearer_env must name an environment variable");
                }
                "bearer"
            }
            None => "anonymous",
        };
        Ok((url, tls, auth))
    }
}

fn read_file(path: &Path, label: &str) -> Result<Option<Vec<u8>>, String> {
    let error = |op, e| format!("{op} {label}: {}", crate::errors::stable_io(&e));
    let file = match OpenOptions::new()
        .read(true)
        .custom_flags(libc::O_NONBLOCK)
        .open(path)
    {
        Ok(file) => file,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(e) => return Err(error("open", e)),
    };
    if !file.metadata().map_err(|e| error("inspect", e))?.is_file() {
        return Err(format!("{label} must be a regular file"));
    }
    let mut bytes = Vec::new();
    file.take((MAX_LOCAL_FILE_BYTES + 1) as u64)
        .read_to_end(&mut bytes)
        .map_err(|e| error("read", e))?;
    if bytes.len() > MAX_LOCAL_FILE_BYTES {
        return Err(format!("{label} exceeds 1 MiB"));
    }
    Ok(Some(bytes))
}

fn servers() -> Result<BTreeMap<String, Server>, String> {
    let dir = crate::auth::user_config_dir()?;
    if !dir.is_absolute() {
        return Err("user configuration directory must be absolute".into());
    }
    let Some(bytes) = read_file(&dir.join("mcp.json"), "mcp.json")? else {
        return Ok(BTreeMap::new());
    };
    // Serde's messages can contain raw field names and values from malformed files.
    let Object(config): Object<Config> = serde_json::from_slice(&bytes).map_err(|e| {
        format!("invalid mcp.json at line {}, column {}; expected a servers object with unique aliases and only url, ca_file, bearer_env, read_only_tools, and description fields", e.line(), e.column())
    })?;
    Ok(config.servers)
}

fn valid_alias(alias: &str) -> bool {
    let mut bytes = alias.bytes();
    alias.len() <= 32
        && bytes.next().is_some_and(|b| b.is_ascii_lowercase())
        && bytes.all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || matches!(b, b'-' | b'_'))
}

/// Lists validated local MCP configuration without loading credentials, CA files, or clients.
pub(crate) fn list() -> Result<String, String> {
    let mut output = String::new();
    for (alias, server) in servers()? {
        if !valid_alias(&alias) {
            return Err("mcp.json server aliases must match [a-z][a-z0-9_-]{0,31}".into());
        }
        let (url, tls, auth) = server
            .validated()
            .map_err(|e| format!("mcp.json server {alias}: {e}"))?;
        writeln!(output, "{alias}\t{url}\ttls={tls}\tauth={auth}").unwrap();
    }
    Ok(output)
}

/// Discovers tools on one explicitly selected server without invoking any.
pub(crate) fn inspect(alias: &str) -> Result<String, String> {
    if !valid_alias(alias) {
        return Err("MCP server aliases must match [a-z][a-z0-9_-]{0,31}".into());
    }
    let mut servers = servers()?;
    let server = servers
        .remove(alias)
        .ok_or_else(|| format!("MCP server {alias} is not configured in mcp.json"))?;
    let error = |e: &str| format!("MCP server {alias}: {e}");
    let (url, _, _) = server.validated().map_err(error)?;
    let http = http::Http::new(
        http::Http::endpoint(&url).map_err(error)?,
        server.ca_file.as_deref(),
        server.bearer_env.as_deref(),
    )
    .map_err(|e| error(&e))?;
    let (tools, session) = with_runtime(|runtime| runtime.block_on(protocol::inspect(&http)))
        .and_then(|result| result)
        .map_err(|e| error(&e.message))?;
    let mut output = format!("MCP protocol {}\n", protocol::VERSION);
    for (name, tool) in tools {
        let display = |mut text: String| {
            for secret in [
                http.token(),
                session.as_ref().and_then(|id| id.to_str().ok()),
            ]
            .into_iter()
            .flatten()
            {
                text = text.replace(secret, "[redacted]");
            }
            crate::errors::quote(&text)
        };
        writeln!(output, "{}\t{}", display(name), display(tool.description)).unwrap();
    }
    Ok(output)
}
