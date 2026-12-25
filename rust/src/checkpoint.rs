use base64::{engine::general_purpose::STANDARD, Engine};
use serde::Deserialize;
use serde_json::{json, value::RawValue, Map, Value};
use sha2::{Digest, Sha256};
use std::collections::{BTreeMap, HashMap, HashSet};
use std::fs::{self, File, OpenOptions};
use std::io::Write;
use std::os::fd::{AsRawFd, IntoRawFd};
use std::os::unix::fs::{DirBuilderExt, OpenOptionsExt, PermissionsExt};
use std::path::PathBuf;
use std::sync::{Mutex, OnceLock};

mod legacy;
mod listing;

pub(crate) use listing::{first_message, list, read, scan, SavedSession};

#[derive(Default)]
struct Leases {
    files: HashMap<String, File>,
    api_owners: HashSet<String>,
}

#[derive(Clone, Copy)]
enum Opening {
    Save,
    Resume,
    ApiResume,
}

static LOCKS: OnceLock<Mutex<Leases>> = OnceLock::new();

#[cfg(test)]
thread_local! {
    static CLOSE_ERROR: std::cell::Cell<Option<i32>> = const { std::cell::Cell::new(None) };
    static DIRECTORY_SYNC_ERROR: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

/// Fail_next_directory_sync injects one error after real checkpoint replacement for boundary tests.
#[cfg(test)]
pub(crate) fn fail_next_directory_sync() {
    DIRECTORY_SYNC_ERROR.with(|error| error.set(true));
}

/// Directory returns the private cache location of a validated session ID.
pub fn directory(id: &str) -> Result<PathBuf, String> {
    if id.len() != 16
        || !id
            .bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
    {
        return Err(format!(
            "invalid session ID {id:?}: expected 16 lowercase hex digits"
        ));
    }
    let root = crate::cache::directory().ok_or("user cache directory is unavailable")?;
    Ok(root.join("reagent/sessions").join(id))
}

fn private(path: &std::path::Path, create: bool) -> Result<(), String> {
    if create {
        fs::DirBuilder::new()
            .recursive(true)
            .mode(0o700)
            .create(path)
            .map_err(|e| format!("create session directory: {}", crate::errors::stable_io(&e)))?;
    }
    let info = fs::symlink_metadata(path).map_err(|e| {
        format!(
            "inspect session directory: {}",
            crate::errors::stable_io(&e)
        )
    })?;
    if !info.is_dir() || info.permissions().mode() & 0o777 != 0o700 {
        return Err(format!(
            "session directory {} must be private (0700) and not a symlink",
            path.display()
        ));
    }
    Ok(())
}

fn open(id: &str, create: bool, opening: Opening) -> Result<(PathBuf, bool), String> {
    let dir = directory(id)?;
    let mut locks = LOCKS
        .get_or_init(|| Mutex::new(Leases::default()))
        .lock()
        .unwrap();
    match opening {
        Opening::Resume if locks.api_owners.contains(id) => {
            return Err(format!("session {id} already has a live API owner"));
        }
        Opening::ApiResume if !locks.api_owners.contains(id) => {
            return Err(format!("session {id} has no API ownership reservation"));
        }
        _ => {}
    }
    if locks.files.contains_key(id) {
        return Ok((dir, false));
    }
    private(dir.parent().unwrap(), create).map_err(|e| format!("open session store: {e}"))?;
    if create {
        fs::DirBuilder::new()
            .mode(0o700)
            .create(&dir)
            .map_err(|e| format!("create session {id}: {}", crate::errors::stable_io(&e)))?;
    }
    private(&dir, false).map_err(|e| format!("open session {id}: {e}"))?;
    let lock = OpenOptions::new()
        .create(true)
        .read(true)
        .write(true)
        .mode(0o600)
        .custom_flags(libc::O_NOFOLLOW)
        .open(dir.join("lock"))
        .map_err(|e| format!("open session lock: {}", crate::errors::stable_io(&e)))?;
    // `owned` may hold the lock for an instant from another process; outlast it, not an owner.
    let mut tries = 0;
    while unsafe { libc::flock(lock.as_raw_fd(), libc::LOCK_EX | libc::LOCK_NB) } != 0 {
        tries += 1;
        if tries == 20 {
            return Err(format!("session {id} is already open or cannot be locked"));
        }
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    locks.files.insert(id.into(), lock);
    Ok((dir, true))
}

/// Owned reports whether a live process, this one included, holds the Session's checkpoint lease.
pub(crate) fn owned(id: &str) -> bool {
    let Ok(dir) = directory(id) else {
        return false;
    };
    let Ok(lock) = OpenOptions::new()
        .read(true)
        .custom_flags(libc::O_NOFOLLOW)
        .open(dir.join("lock"))
    else {
        return false;
    };
    // Taking the lock proves nobody holds it; closing the file gives it straight back.
    unsafe { libc::flock(lock.as_raw_fd(), libc::LOCK_EX | libc::LOCK_NB) != 0 }
}

/// Claim_api reserves exclusive API ownership atomically against legacy resume and API openings.
pub(crate) fn claim_api(id: &str) -> Result<(), String> {
    let mut locks = LOCKS
        .get_or_init(|| Mutex::new(Leases::default()))
        .lock()
        .unwrap();
    if locks.files.contains_key(id) || locks.api_owners.contains(id) {
        return Err(format!("session {id} already has a live owner"));
    }
    locks.api_owners.insert(id.into());
    Ok(())
}

/// Claim_loaded_api atomically transfers the trusted CLI loader's existing lease to one API owner.
pub(crate) fn claim_loaded_api(id: &str) -> Result<(), String> {
    let mut locks = LOCKS
        .get_or_init(|| Mutex::new(Leases::default()))
        .lock()
        .unwrap();
    if locks.api_owners.contains(id) || !locks.files.contains_key(id) {
        return Err(format!(
            "session {id} has no transferable CLI checkpoint lease"
        ));
    }
    locks.api_owners.insert(id.into());
    Ok(())
}

/// Release_api releases only an API owner's reservation and checkpoint lease.
pub(crate) fn release_api(id: &str) {
    let mut locks = LOCKS.get().unwrap().lock().unwrap();
    if locks.api_owners.remove(id) {
        locks.files.remove(id);
    }
}

/// Close releases a legacy checkpoint lease without disturbing an API owner.
pub fn close(id: &str) {
    if let Some(locks) = LOCKS.get() {
        let mut locks = locks.lock().unwrap();
        if !locks.api_owners.contains(id) {
            locks.files.remove(id);
        }
    }
}

fn ordered(value: &Value, fields: &[&str]) -> Value {
    let mut map = Map::new();
    for key in fields {
        if let Some(v) = value.get(*key) {
            map.insert((*key).into(), v.clone());
        }
    }
    Value::Object(map)
}

fn sort_map(value: &Value) -> Value {
    match value {
        Value::Object(map) => {
            let sorted: BTreeMap<_, _> =
                map.iter().map(|(k, v)| (k.clone(), sort_map(v))).collect();
            Value::Object(sorted.into_iter().collect())
        }
        Value::Array(a) => Value::Array(a.iter().map(sort_map).collect()),
        _ => value.clone(),
    }
}

fn usage(v: &Value) -> Value {
    let mut result = json!({"known":v["known"].as_bool().unwrap_or(false),"input_tokens":v["input_tokens"].as_i64().unwrap_or(0),"cached_input_tokens":v["cached_input_tokens"].as_i64().unwrap_or(0),"output_tokens":v["output_tokens"].as_i64().unwrap_or(0),"reasoning_tokens":v["reasoning_tokens"].as_i64().unwrap_or(0)});
    if v["unreported_attempts"].as_i64().unwrap_or(0) != 0 {
        result["unreported_attempts"] = v["unreported_attempts"].clone();
    }
    result
}

fn raw(value: &mut Value, decode: bool) -> Result<(), String> {
    if value.is_null() {
        return Ok(());
    }
    if decode {
        let bytes = value
            .as_str()
            .and_then(|s| STANDARD.decode(s).ok())
            .ok_or("checkpoint raw data must be a base64 string or null")?;
        *value = crate::raw::new(&bytes);
    } else {
        let bytes = crate::raw::bytes(value).unwrap_or_else(|| crate::types::json_bytes(value));
        *value = Value::String(STANDARD.encode(bytes));
    }
    Ok(())
}

fn user(value: &mut Value, decode: bool) -> Result<(), String> {
    // New API input keeps its literal bytes while the ordinary v2 string remains Go-compatible.
    if decode {
        if let Some(encoded) = value
            .as_object_mut()
            .and_then(|user| user.remove("text_bytes"))
        {
            let bytes = encoded
                .as_str()
                .and_then(|encoded| STANDARD.decode(encoded).ok())
                .ok_or("checkpoint user text_bytes must be base64")?;
            value["text"] = crate::raw::string(&bytes);
        }
    } else if value["attribution"].is_object() {
        if let Some(bytes) = crate::raw::string_bytes(&value["text"])
            .filter(|bytes| std::str::from_utf8(bytes).is_err())
        {
            value["text_bytes"] = json!(STANDARD.encode(bytes));
        }
    }
    for key in ["workspace", "roster", "images", "time"] {
        if let Some(v) = value.get_mut(key) {
            raw(v, decode)?;
            if key == "images" && decode {
                *v = crate::raw::parse(v)?;
            }
        }
    }
    if !decode {
        *value = ordered(
            value,
            &[
                "text",
                "workspace",
                "roster",
                "source",
                "job_effect",
                "plan",
                "attribution",
                "text_bytes",
                "images",
                "time",
                "note",
            ],
        );
    }
    Ok(())
}

fn outcome(value: &mut Value, decode: bool) -> Result<(), String> {
    if let Some(v) = value.get_mut("data") {
        raw(v, decode)?;
    }
    if !decode {
        *value = ordered(
            value,
            &[
                "workspace",
                "ok",
                "code",
                "message",
                "data",
                "truncated",
                "effect",
            ],
        );
    }
    Ok(())
}

fn convert_raw(cp: &mut Value, decode: bool) -> Result<(), String> {
    if let Some(entries) = cp["history"].as_array_mut() {
        for e in entries {
            if let Some(u) = e.get_mut("user").filter(|u| !u.is_null()) {
                user(u, decode)?;
            }
            if let Some(a) = e.get_mut("assistant").filter(|a| !a.is_null()) {
                if let Some(items) = a
                    .get_mut("native")
                    .and_then(|n| n.get_mut("items"))
                    .and_then(Value::as_array_mut)
                {
                    for i in items {
                        raw(i, decode)?;
                    }
                }
                if !decode {
                    a["native"] = ordered(&a["native"], &["provider", "items"]);
                    a["usage"] = usage(&a["usage"]);
                    if let Some(blocks) = a["blocks"].as_array_mut() {
                        for b in blocks {
                            if let Some(c) = b.get_mut("call") {
                                *c = ordered(c, &["call_id", "name", "arguments"]);
                            }
                            *b = ordered(b, &["kind", "text", "call", "search", "citations"]);
                        }
                    }
                    *a = ordered(a, &["response_id", "model", "blocks", "native", "usage"]);
                }
            }
            if let Some(t) = e.get_mut("tool").filter(|t| !t.is_null()) {
                outcome(&mut t["outcome"], decode)?;
                if !decode {
                    *t = ordered(t, &["call_id", "name", "outcome"]);
                }
            }
            if !decode {
                *e = ordered(
                    e,
                    &["kind", "user", "assistant", "tool", "shell", "summary"],
                );
            }
        }
    }
    if let Some(u) = cp.get_mut("pending_submission").filter(|u| !u.is_null()) {
        user(u, decode)?;
    }
    if let Some(map) = cp
        .get_mut("gc_state")
        .and_then(|g| g.get_mut("inherited"))
        .and_then(Value::as_object_mut)
    {
        for (_, v) in map {
            outcome(v, decode)?;
        }
    }
    Ok(())
}

const FIELDS: &[&str] = &[
    "version",
    "id",
    "provider",
    "model",
    "effort",
    "fast",
    "launch",
    "active",
    "origin",
    "tool_free",
    "instructions",
    "host_tools",
    "web_search",
    "image_generation",
    "no_exec",
    "read_only",
    "plan",
    "no_project_instructions",
    "project_instructions",
    "launch_instructions",
    "max_steps",
    "max_tool_calls",
    "model_retry_window",
    "in_run_compact",
    "context_window_tokens",
    "context_gc_age_steps",
    "context_gc_consolidate",
    "context_gc",
    "gc_state",
    "gc_requests",
    "agents",
    "agent_questions",
    "agent_roster",
    "agent_subtree",
    "report_friction",
    "auto_compact_off",
    "history",
    "pending_submission",
    "first_message",
    "seen",
    "handoff",
    "compacted_plan",
    "blocked",
    "last_status",
    "last_reason",
    "last_trace",
    "last_request",
    "tokens_per_byte",
    "usage",
    "phase",
    "in_flight",
    "prompt",
];

fn state(session: &crate::runtime::Session, phase: &str, in_flight: &str) -> Value {
    let c = &session.config;
    let s = &session.state;
    let mut cp = Map::new();
    for key in FIELDS {
        let default = match *key {
            "version" => json!(2),
            "id" => c.get("session_id").unwrap_or(&s["session_id"]).clone(),
            "effort" => c["reasoning_effort"].clone(),
            "launch" => s
                .get("launch")
                .cloned()
                .unwrap_or_else(|| c["workspace"].clone()),
            "active" => c["workspace"].clone(),
            "launch_instructions" => c["project_instructions"].clone(),
            "history" => {
                let restored_array = s["id"] == s["session_id"] && s["history"].is_array();
                if session.history.is_empty() && !restored_array {
                    Value::Null
                } else {
                    json!(session.history)
                }
            }
            "phase" => json!(phase),
            "in_flight" => json!(in_flight),
            "gc_state" => s
                .get("gc")
                .cloned()
                .unwrap_or_else(|| json!({"last_pass":0})),
            "seen" => json!({}),
            "last_request" => usage(&Value::Null),
            "usage" => usage(&json!({"known":true})),
            "tokens_per_byte" => json!(0),
            "compacted_plan" | "blocked" | "last_trace" => json!(""),
            "max_steps" | "max_tool_calls" | "model_retry_window" => json!(0),
            "fast"
            | "read_only"
            | "plan"
            | "no_project_instructions"
            | "in_run_compact"
            | "context_gc"
            | "agents"
            | "agent_questions"
            | "report_friction"
            | "auto_compact_off" => json!(false),
            _ => Value::Null,
        };
        let v = if [
            "version",
            "id",
            "history",
            "phase",
            "in_flight",
            "effort",
            "active",
        ]
        .contains(key)
        {
            default
        } else {
            let config_owned = [
                "provider",
                "model",
                "fast",
                "origin",
                "tool_free",
                "instructions",
                "host_tools",
                "web_search",
                "image_generation",
                "no_exec",
                "read_only",
                "no_project_instructions",
                "project_instructions",
                "max_steps",
                "max_tool_calls",
                "model_retry_window",
                "in_run_compact",
                "context_window_tokens",
                "context_gc_age_steps",
                "context_gc_consolidate",
                "context_gc",
                "agents",
                "agent_questions",
                "report_friction",
                "prompt",
            ]
            .contains(key);
            if config_owned {
                c.get(*key).or_else(|| s.get(*key))
            } else {
                s.get(*key).or_else(|| c.get(*key))
            }
            .cloned()
            .unwrap_or(default)
        };
        let optional = [
            "fast",
            "origin",
            "tool_free",
            "instructions",
            "host_tools",
            "web_search",
            "image_generation",
            "no_exec",
            "project_instructions",
            "launch_instructions",
            "context_window_tokens",
            "context_gc_age_steps",
            "context_gc_consolidate",
            "gc_requests",
            "agent_questions",
            "agent_roster",
            "agent_subtree",
            "pending_submission",
            "first_message",
            "last_status",
            "last_reason",
            "handoff",
            "in_flight",
            "prompt",
        ]
        .contains(key);
        let empty = v.is_null()
            || v == json!("")
            || v == json!(0)
            || v == json!(false)
            || v.as_array().is_some_and(|a| a.is_empty());
        if !optional
            || !empty
            || (["project_instructions", "launch_instructions"].contains(key) && v.is_string())
        {
            cp.insert((*key).into(), v);
        }
    }
    let mut cp = Value::Object(cp);
    let (roster, subtree) = crate::agents::snapshot(session);
    if !roster.is_null() {
        if roster.as_array().is_some_and(|a| !a.is_empty()) {
            cp["agent_roster"] = roster;
        }
        cp["agent_subtree"] = subtree;
    }
    cp = ordered(&cp, FIELDS);
    let jobs = session.tools.jobs.outstanding();
    if !jobs.is_empty() {
        cp["outstanding_jobs"] = Value::Array(jobs);
    }
    cp["seen"] = sort_map(&cp["seen"]);
    if let Some(seen) = s.get("seen_calls") {
        cp["seen"] = sort_map(seen);
    }
    for key in ["usage", "last_request"] {
        cp[key] = usage(&cp[key]);
    }
    let gc = &mut cp["gc_state"];
    for key in ["dropped", "paths", "inherited"] {
        if let Some(v) = gc.get_mut(key) {
            *v = sort_map(v);
        }
    }
    if let Some(dropped) = gc.get_mut("dropped").and_then(Value::as_object_mut) {
        for value in dropped.values_mut() {
            *value = ordered(value, &["reason", "step", "placeholder"]);
        }
    }
    *gc = ordered(gc, &["dropped", "paths", "last_pass", "inherited"]);
    cp
}

fn canonical(v: &Value) -> Vec<u8> {
    crate::types::canonical_json(v).into_bytes()
}

fn envelope(cp: &Value) -> Result<Vec<u8>, String> {
    let mut persisted = cp.clone();
    convert_raw(&mut persisted, false)?;
    if let Some(roster) = persisted
        .get_mut("agent_roster")
        .and_then(Value::as_array_mut)
    {
        for record in roster {
            *record = crate::agents::thread_record(record);
            record.as_object_mut().unwrap().remove("depth");
        }
    }
    if let Some(subtree) = persisted.get_mut("agent_subtree").filter(|v| v.is_object()) {
        if let Some(records) = subtree.get_mut("threads").and_then(Value::as_array_mut) {
            for record in records {
                *record = crate::agents::thread_record(record);
            }
        }
        if let Some(cost) = subtree.get_mut("total_cost") {
            *cost = usage(cost);
        }
        *subtree = ordered(
            subtree,
            &[
                "threads",
                "total_cost",
                "total_agents",
                "next_offset",
                "accounting_complete",
            ],
        );
    }
    let bytes = canonical(&persisted);
    let digest = format!("{:x}", Sha256::digest(&bytes));
    let state = String::from_utf8(bytes).unwrap();
    Ok(format!(
        "{{\"version\":2,\"id\":{},\"state\":{},\"sha256\":{}}}",
        serde_json::to_string(&cp["id"]).unwrap(),
        state,
        serde_json::to_string(&digest).unwrap()
    )
    .into_bytes())
}

fn close_checkpoint(file: File) -> std::io::Result<()> {
    // Close consumes the descriptor even on error; retrying could close a reused FD.
    let error = if unsafe { libc::close(file.into_raw_fd()) } != 0 {
        Some(std::io::Error::last_os_error())
    } else {
        None
    };
    #[cfg(test)]
    let error = CLOSE_ERROR
        .with(|fault| fault.take())
        .map(std::io::Error::from_raw_os_error)
        .or(error);
    match error {
        Some(error) => Err(error),
        None => Ok(()),
    }
}

/// Save persists an execution barrier without replaying any pending work.
pub fn save(
    session: &mut crate::runtime::Session,
    phase: &str,
    in_flight: &str,
) -> Result<(), String> {
    if !session.config["checkpoint_enabled"]
        .as_bool()
        .unwrap_or(false)
        || session.config["scripted"]
            .as_str()
            .is_some_and(|x| !x.is_empty())
        || session.config["agent"].as_bool().unwrap_or(false)
    {
        return Ok(());
    }
    let preview = listing::first_message(&session.state, &session.history);
    if !preview.is_empty() {
        session.state["first_message"] = json!(preview);
    }
    let cp = state(session, phase, in_flight);
    let id = cp["id"].as_str().ok_or("session ID is missing")?;
    let (dir, _) = open(id, !directory(id)?.exists(), Opening::Save)?;
    let body = envelope(&cp)?;
    let staged = dir.join(format!(".checkpoint-{}", crate::types::new_id()));
    let result = (|| {
        let mut file = OpenOptions::new()
            .write(true)
            .create_new(true)
            .mode(0o600)
            .open(&staged)
            .map_err(|e| format!("stage checkpoint: {}", crate::errors::stable_io(&e)))?;
        file.write_all(&body)
            .map_err(|e| format!("write checkpoint: {}", crate::errors::stable_io(&e)))?;
        file.sync_all()
            .map_err(|e| format!("sync checkpoint: {}", crate::errors::stable_io(&e)))?;
        close_checkpoint(file)
            .map_err(|e| format!("close checkpoint: {}", crate::errors::stable_io(&e)))?;
        let destination = dir.join("checkpoint.json");
        // os.Rename rejects a directory destination before its rename syscall.
        if fs::symlink_metadata(&destination).is_ok_and(|metadata| metadata.is_dir()) {
            return Err("replace checkpoint: path already exists".into());
        }
        fs::rename(&staged, destination)
            .map_err(|e| format!("replace checkpoint: {}", crate::errors::stable_io(&e)))?;
        File::open(&dir)
            .and_then(|f| {
                #[cfg(test)]
                if DIRECTORY_SYNC_ERROR.with(|error| error.replace(false)) {
                    return Err(std::io::Error::from_raw_os_error(libc::EIO));
                }
                f.sync_all()
            })
            .map_err(|e| {
                format!(
                    "sync checkpoint directory: {}",
                    crate::errors::stable_io(&e)
                )
            })
    })();
    let _ = fs::remove_file(staged);
    result.map_err(|e| format!("save session {id}: {e}"))
}

#[derive(Deserialize)]
struct Envelope<'a> {
    version: i64,
    id: String,
    #[serde(borrow)]
    state: &'a RawValue,
    sha256: String,
}

// Match Go's declared JSON types while allowing null zero values and unknown fields.
// RawMessage fields are checked by convert_raw after the containing shapes are valid.
fn valid_checkpoint_type(value: &mut Value, kind: &str) -> bool {
    if value.is_null() {
        return true;
    }
    if let Some(element) = kind.strip_prefix("[]") {
        return value.as_array_mut().is_some_and(|items| {
            items
                .iter_mut()
                .all(|item| valid_checkpoint_type(item, element))
        });
    }
    if let Some(element) = kind.strip_prefix("map:") {
        return value.as_object_mut().is_some_and(|items| {
            items
                .values_mut()
                .all(|item| valid_checkpoint_type(item, element))
        });
    }
    match kind {
        "string" => return value.is_string(),
        "bool" => return value.is_boolean(),
        "int" => return value.as_i64().is_some(),
        "float" => return value.as_f64().is_some_and(f64::is_finite),
        "raw" => return true,
        _ => {}
    }
    let fields = checkpoint_fields(kind);
    let Some(object) = value.as_object_mut() else {
        return false;
    };
    // Go matches tagged struct fields case-insensitively, unlike map keys.
    let mut normalized = Map::new();
    for (name, mut item) in std::mem::take(object) {
        let field = fields.split_whitespace().find_map(|field| {
            let (key, kind) = field.split_once(':').unwrap();
            key.eq_ignore_ascii_case(&name).then_some((key, kind))
        });
        if let Some((key, kind)) = field {
            if !valid_checkpoint_type(&mut item, kind) {
                return false;
            }
            normalized.insert(key.into(), item);
        } else {
            normalized.insert(name, item);
        }
    }
    *object = normalized;
    true
}

fn checkpoint_fields(kind: &str) -> &'static str {
    match kind {
        "checkpoint" => "version:int id:string provider:string model:string effort:string fast:bool \
            launch:string active:string origin:string tool_free:bool instructions:string host_tools:raw web_search:bool image_generation:bool no_exec:bool read_only:bool plan:bool no_project_instructions:bool \
            project_instructions:string launch_instructions:string max_steps:int max_tool_calls:int \
            model_retry_window:int in_run_compact:bool context_window_tokens:int \
            context_gc_age_steps:int context_gc_consolidate:bool context_gc:bool gc_state:gc \
            gc_requests:int agents:bool agent_questions:bool agent_roster:[]thread agent_subtree:subtree \
            report_friction:bool auto:bool auto_enabled:bool auto_fallback_model:string \
            auto_fallback_effort:string auto_usage:usage auto_attempts:int auto_compact_off:bool \
            history:[]entry pending_submission:user first_message:string seen:map:bool handoff:handoff \
            compacted_plan:string blocked:string last_status:string last_reason:string last_trace:string last_request:usage \
            tokens_per_byte:float usage:usage phase:string in_flight:string prompt:prompt outstanding_jobs:[]job",
        "job" => "id:string workspace:string",
        "entry" => "kind:string user:user assistant:response tool:tool shell:shell summary:summary",
        "user" => "text:string workspace:raw roster:raw source:string job_effect:string plan:string attribution:user_attribution text_bytes:string images:raw time:raw note:string",
        "user_attribution" => "request_id:string target:run_ref kind:string boundary_step:int",
        "run_ref" => "session:session_ref run_id:string",
        "session_ref" => "session_id:string instance_id:string",
        "response" => "response_id:string model:string blocks:[]block native:native usage:usage",
        "block" => "kind:string text:string call:call search:search citations:[]source",
        "search" => "query:string sources:[]source error:string",
        "source" => "url:string title:string",
        "call" => "call_id:string name:string arguments:string",
        "native" => "provider:string items:[]raw",
        "usage" => "known:bool input_tokens:int cached_input_tokens:int output_tokens:int \
            reasoning_tokens:int unreported_attempts:int",
        "tool" => "call_id:string name:string outcome:outcome",
        "outcome" => "workspace:string ok:bool code:string message:string data:raw \
            truncated:bool effect:string",
        "shell" => "workspace:string kind:string command:string exit_code:int signal:string \
            interrupted:bool output:string output_bytes_seen:int output_truncated:bool \
            encoding_replaced:bool duration_ms:int",
        "summary" => "text:string replaced_entries:int model:string",
        "gc" => "dropped:map:drop paths:map:string last_pass:int inherited:map:outcome",
        "drop" => "reason:string step:int placeholder:string",
        "handoff" => "text:string plan:string entries:int native_items:int images:[]raw",
        "prompt" => "text:string project:string skills:bool",
        "thread" => "id:string parent_id:string kind:string name:string state:string task:string steps:int \
            cost:usage trace_path:string authority:string context_mode:string effects_unknown:bool",
        "observation" => "id:string parent_id:string kind:string name:string state:string task:string steps:int \
            cost:usage trace_path:string authority:string context_mode:string effects_unknown:bool depth:int",
        "subtree" => "threads:[]observation total_cost:usage total_agents:int next_offset:int accounting_complete:bool",
        _ => unreachable!("unknown checkpoint type"),
    }
}

fn parse(id: &str, bytes: &[u8]) -> Result<Value, String> {
    let corrupt = |why: &str| format!("corrupt session {id}: {why}");
    let env: Envelope =
        serde_json::from_slice(bytes).map_err(|_| corrupt("invalid checkpoint JSON"))?;
    if env.version != 1 && env.version != 2 {
        return Err(format!(
            "session {id} has unsupported checkpoint version {}",
            env.version
        ));
    }
    if env.id != id {
        return Err(corrupt("invalid checkpoint envelope"));
    }
    let legacy_bytes;
    let payload = if env.version == 1 {
        #[derive(Deserialize)]
        #[serde(untagged)]
        enum Bytes {
            Base64(String),
            Array(Vec<Option<u8>>),
            Null,
        }
        let encoded: Bytes = serde_json::from_str(env.state.get())
            .map_err(|_| corrupt("invalid legacy checkpoint payload"))?;
        legacy_bytes = match encoded {
            Bytes::Base64(encoded) => {
                // Go's standard base64 decoder ignores unused trailing bits.
                let decoder = base64::engine::GeneralPurpose::new(
                    &base64::alphabet::STANDARD,
                    base64::engine::general_purpose::GeneralPurposeConfig::new()
                        .with_decode_allow_trailing_bits(true),
                );
                decoder
                    .decode(encoded.replace(['\r', '\n'], ""))
                    .map_err(|_| corrupt("invalid legacy checkpoint payload"))?
            }
            Bytes::Array(bytes) => bytes.into_iter().map(|b| b.unwrap_or(0)).collect(),
            Bytes::Null => Vec::new(),
        };
        legacy_bytes.as_slice()
    } else {
        env.state.get().as_bytes()
    };
    if env.sha256 != format!("{:x}", Sha256::digest(payload)) {
        return Err(corrupt("checkpoint checksum mismatch"));
    }
    let mut cp: Value = if env.version == 1 {
        legacy::decode(payload).map_err(|_| corrupt("invalid legacy checkpoint state"))?
    } else {
        serde_json::from_slice(payload).map_err(|_| corrupt("invalid checkpoint state"))?
    };
    if !cp.is_object() {
        return Err(corrupt("invalid checkpoint state"));
    }
    // The gob decoder already checks the schema and may retain invalid string bytes
    // in internal wrappers, which are deliberately not accepted as v2 JSON strings.
    if env.version == 2 && !valid_checkpoint_type(&mut cp, "checkpoint") {
        return Err(corrupt("invalid checkpoint state"));
    }
    if let Some(jobs) = cp["outstanding_jobs"].as_array() {
        if jobs.iter().any(|job| {
            ["id", "workspace"]
                .iter()
                .any(|key| job[key].as_str().unwrap_or("").is_empty())
        }) {
            return Err(corrupt("invalid outstanding job"));
        }
    }
    convert_raw(&mut cp, true).map_err(|e| corrupt(&e))?;
    for path in ["/agent_roster", "/agent_subtree/threads"] {
        if let Some(records) = cp.pointer_mut(path).and_then(Value::as_array_mut) {
            for record in records {
                if let Some(record) = record.as_object_mut() {
                    if !record.contains_key("kind") || (env.version == 1 && record["kind"] == "") {
                        record.insert("kind".into(), json!("task"));
                    }
                }
            }
        }
    }
    if cp["version"] != env.version {
        return Err(corrupt("mismatched version"));
    }
    if cp["id"] != id
        || ["launch", "provider", "model"]
            .iter()
            .any(|k| cp[k].as_str().unwrap_or("").is_empty())
        || [
            "max_steps",
            "max_tool_calls",
            "model_retry_window",
            "context_window_tokens",
        ]
        .iter()
        .any(|k| cp[k].as_i64().unwrap_or(0) < 0)
    {
        return Err(corrupt("invalid configuration"));
    }
    let phase = cp["phase"].as_str().unwrap_or("");
    if !["idle", "model", "accepted", "tool", "terminal"].contains(&phase) {
        return Err(corrupt("unknown checkpoint phase"));
    }
    let mut pending: HashMap<String, String> = HashMap::new();
    let mut accepted = HashSet::new();
    for (i, e) in cp["history"]
        .as_array()
        .map(Vec::as_slice)
        .unwrap_or(&[])
        .iter()
        .enumerate()
    {
        let kind = e["kind"].as_str().unwrap_or("");
        let keys: Vec<_> = ["user", "assistant", "tool", "shell", "summary"]
            .into_iter()
            .filter(|k| !e[k].is_null())
            .collect();
        if keys.len() != 1
            || (["user", "assistant", "tool", "shell", "summary"].contains(&kind)
                && keys[0] != kind)
        {
            return Err(corrupt(&format!("entry {}", i + 1)));
        }
        if let Some(blocks) = e["assistant"]["blocks"].as_array() {
            for b in blocks {
                if b["kind"] != "tool_call" {
                    continue;
                }
                let call = &b["call"];
                let cid = call["call_id"].as_str().unwrap_or("");
                let name = call["name"].as_str().unwrap_or("");
                if cid.is_empty()
                    || name.is_empty()
                    || !accepted.insert(cid.to_string())
                    || cp["seen"][cid] != true
                {
                    return Err(corrupt(&format!("invalid call in entry {}", i + 1)));
                }
                pending.insert(cid.into(), name.into());
            }
        }
        if !e["tool"].is_null() {
            let t = &e["tool"];
            let cid = t["call_id"].as_str().unwrap_or("");
            if pending.remove(cid).as_deref() != t["name"].as_str() {
                return Err(corrupt(&format!("unmatched result in entry {}", i + 1)));
            }
        }
    }
    let flight = cp["in_flight"].as_str().unwrap_or("");
    if phase == "tool" && !pending.contains_key(flight) {
        return Err(corrupt("missing in-flight call"));
    }
    if phase != "tool" && !flight.is_empty() {
        return Err(corrupt("unexpected in-flight call"));
    }
    if !pending.is_empty() && phase != "tool" && phase != "accepted" {
        return Err(corrupt("unresolved calls outside an accepted batch"));
    }
    if let Some(n) = cp["handoff"]["entries"].as_i64() {
        if n < 0 || n as usize > cp["history"].as_array().map_or(0, Vec::len) {
            return Err(corrupt("handoff"));
        }
    }
    Ok(cp)
}

/// Load validates a v2 JSON or legacy v1 gob checkpoint and returns normalized runtime state.
pub fn load(id: &str) -> Result<Value, String> {
    load_with(id, Opening::Resume)
}

/// Load_api validates saved state under an already-claimed API reservation.
pub(crate) fn load_api(id: &str) -> Result<Value, String> {
    load_with(id, Opening::ApiResume)
}

fn load_with(id: &str, opening: Opening) -> Result<Value, String> {
    let (dir, acquired) = open(id, false, opening)?;
    let result = (|| {
        let path = dir.join("checkpoint.json");
        let info = fs::symlink_metadata(&path)
            .map_err(|e| format!("session {id} checkpoint: {}", crate::errors::stable_io(&e)))?;
        if !info.is_file() || info.permissions().mode() & 0o777 != 0o600 {
            return Err(format!(
                "session {id} checkpoint is not a private regular file"
            ));
        }
        let bytes = fs::read(path)
            .map_err(|e| format!("read session {id}: {}", crate::errors::stable_io(&e)))?;
        let cp = parse(id, &bytes)?;
        Ok(restored(id, cp))
    })();
    if result.is_err() && acquired && matches!(opening, Opening::Resume) {
        close(id);
    }
    result
}

fn restored(id: &str, cp: Value) -> Value {
    let mut config = Map::new();
    for key in [
        "provider",
        "model",
        "fast",
        "origin",
        "tool_free",
        "instructions",
        "host_tools",
        "web_search",
        "image_generation",
        "no_exec",
        "read_only",
        "plan",
        "no_project_instructions",
        "project_instructions",
        "max_steps",
        "max_tool_calls",
        "model_retry_window",
        "in_run_compact",
        "context_window_tokens",
        "context_gc_age_steps",
        "context_gc_consolidate",
        "context_gc",
        "agents",
        "agent_questions",
        "report_friction",
        "prompt",
    ] {
        if let Some(v) = cp.get(key) {
            config.insert(key.into(), v.clone());
        }
    }
    let project = if cp["active"] == cp["launch"] {
        &cp["project_instructions"]
    } else {
        &cp["launch_instructions"]
    };
    config.insert("project_instructions".into(), project.clone());
    config.insert("session_id".into(), json!(id));
    config.insert("reasoning_effort".into(), cp["effort"].clone());
    config.insert("workspace".into(), cp["launch"].clone());
    config.insert("checkpoint_enabled".into(), json!(true));
    let mut s = cp.clone();
    // The saved model and effort are the last active pair, not the old router fallback.
    for key in [
        "auto",
        "auto_enabled",
        "auto_fallback_model",
        "auto_fallback_effort",
        "auto_usage",
        "auto_attempts",
    ] {
        s.as_object_mut().unwrap().remove(key);
    }
    let preview = listing::first_message(&cp, cp["history"].as_array().map_or(&[], Vec::as_slice));
    if !preview.is_empty() {
        s["first_message"] = json!(preview);
    }
    s["launch_instructions"] = project.clone();
    s["seen_calls"] = cp["seen"].clone();
    s["session_id"] = json!(id);
    s["gc"] = cp["gc_state"].clone();
    s["recovery_workspace"] = cp["active"].clone();
    if cp["context_gc"] == true && cp["gc_requests"].as_u64().unwrap_or(0) == 0 {
        s["gc_requests"] = json!(cp["history"].as_array().map_or(0, |history| history
            .iter()
            .filter(|entry| !entry["assistant"].is_null())
            .count()));
    }
    json!({"config":config,"history":cp["history"],"state":s,"checkpoint":cp})
}

/// Recover records interrupted work as observations without replaying or reattaching to it.
pub fn recover(session: &mut crate::runtime::Session) -> Result<String, String> {
    crate::agents::restore(session);
    let phase = session.state["phase"].as_str().unwrap_or("idle");
    let interrupted =
        !["idle", "terminal"].contains(&phase) || !session.state["pending_submission"].is_null();
    let mut notice = if interrupted {
        recover_interrupted(session)
    } else {
        String::new()
    };
    // Append after any missing ToolResults. A launched job is not another pending tool call.
    if let Some(Value::Array(jobs)) = session
        .state
        .as_object_mut()
        .unwrap()
        .remove("outstanding_jobs")
    {
        for job in &jobs {
            let observation = json!({"job_id":job["id"], "workspace":job["workspace"],
                "code":"recovery_effect_unknown", "effect":"unknown"});
            let text = format!("Background command result unobserved on resume (runtime observation). No job was restarted or reattached; inspect effects before retrying.\n{}", crate::types::json_string(&observation));
            session
                .history
                .push(json!({"kind":"user","user":{"source":"exec_job","job_effect":"unknown","text":text}}));
        }
        if !jobs.is_empty() {
            if !notice.is_empty() {
                notice.push_str("; ");
            }
            notice.push_str(&format!("{} background job result(s) unobserved; effects are unknown; no jobs were restarted or reattached", jobs.len()));
        }
    }
    if !notice.is_empty() {
        let phase = session.state["phase"].as_str().unwrap_or("idle").to_owned();
        save(session, &phase, "")?;
    }
    Ok(notice)
}

fn recover_interrupted(session: &mut crate::runtime::Session) -> String {
    let mut calls = Vec::new();
    let mut results = HashSet::new();
    for e in &session.history {
        if let Some(blocks) = e["assistant"]["blocks"].as_array() {
            for b in blocks {
                if b["kind"] == "tool_call" {
                    calls.push(b["call"].clone());
                }
            }
        }
        if let Some(id) = e["tool"]["call_id"].as_str() {
            results.insert(id.to_string());
        }
    }
    let workspace = session
        .state
        .get("recovery_workspace")
        .unwrap_or(&session.config["workspace"])
        .clone();
    let mut unknown = false;
    for call in calls {
        if results.contains(call["call_id"].as_str().unwrap_or("")) {
            continue;
        }
        let flight = call["call_id"] == session.state["in_flight"];
        unknown |= flight;
        let (code, message, effect) = if flight {
            (
                "recovery_effect_unknown",
                "recovery: call was in flight; effects are unknown; inspect before continuing",
                "unknown",
            )
        } else {
            ("not_executed", "recovery: call was not executed", "none")
        };
        // A call that selected another root is attributed to the root it named.
        let workspace = serde_json::from_str::<Value>(call["arguments"].as_str().unwrap_or(""))
            .ok()
            .and_then(|args| args["workspace"].as_str().map(|root| json!(root)))
            .unwrap_or_else(|| workspace.clone());
        session.history.push(json!({"kind":"tool","tool":{"call_id":call["call_id"],"name":call["name"],"outcome":{"workspace":workspace,"ok":false,"code":code,"message":message,"data":null,"truncated":false,"effect":effect}}}));
    }
    let pending = !session.state["pending_submission"].is_null();
    if pending {
        session
            .history
            .push(json!({"kind":"user","user":session.state["pending_submission"]}));
        session
            .state
            .as_object_mut()
            .unwrap()
            .remove("pending_submission");
    }
    session.state["blocked"] = json!("");
    session.state["phase"] = json!("terminal");
    session.state["in_flight"] = json!("");
    let mut message = "interrupted session restored; no pending model request or tool was restarted; send a new message".to_string();
    if pending {
        message.push_str(
            "; the message submitted before compaction was retained but not sent to the model",
        );
    }
    if unknown {
        message.push_str(
            "; an in-flight tool has unknown effects; inspect them before further changes",
        );
    }
    message
}

#[cfg(test)]
mod tests {
    use super::*;
    fn cp() -> Value {
        json!({"version":2,"id":"0123456789abcdef","provider":"openai","model":"test","launch":"/tmp","max_steps":0,"max_tool_calls":0,"model_retry_window":0,"gc_state":{"last_pass":0},"history":[{"kind":"user","user":{"text":"<hello>","workspace":{"kind":"workspace_state"}}}],"seen":{},"phase":"terminal"})
    }
    fn checked_envelope(state: &Value) -> Vec<u8> {
        let bytes = canonical(state);
        let digest = format!("{:x}", Sha256::digest(&bytes));
        format!(
            "{{\"version\":2,\"id\":\"0123456789abcdef\",\"state\":{},\"sha256\":\"{digest}\"}}",
            String::from_utf8(bytes).unwrap()
        )
        .into_bytes()
    }

    #[test]
    fn restored_project_uses_launch_text_but_keeps_recorded_prompt() {
        for active in ["/tmp", "/other"] {
            for launch in [Value::Null, json!(""), json!("launch project")] {
                let mut original = cp();
                original["active"] = json!(active);
                original["project_instructions"] = json!("active project");
                original["launch_instructions"] = launch.clone();
                original["prompt"] = json!({"text":"recorded prompt","project":"recorded project"});
                let saved = restored("0123456789abcdef", original.clone());
                let expected = if active == "/tmp" {
                    json!("active project")
                } else {
                    launch
                };
                assert_eq!(saved["config"]["project_instructions"], expected);
                assert_eq!(saved["state"]["launch_instructions"], expected);
                assert_eq!(saved["config"]["workspace"], "/tmp");
                assert_eq!(saved["state"]["recovery_workspace"], active);
                assert_eq!(saved["config"]["prompt"], original["prompt"]);
                let request =
                    crate::context::build_context(&saved["config"], json!({}), &[], json!([]));
                assert_eq!(request["instructions"], "recorded prompt");
            }
        }
    }

    #[test]
    fn typed_state_accepts_go_nulls_and_unknown_fields() {
        let mut persisted: Value = serde_json::from_slice(&envelope(&cp()).unwrap()).unwrap();
        let state = &mut persisted["state"];
        state["read_only"] = Value::Null;
        state["history"][0]["user"]["text"] = Value::Null;
        state["history"][0]["tool"] = Value::Null;
        state["history"][0]["assistant"] = Value::Null;
        state["usage"] = json!({"known":null,"input_tokens":null,"future":[]});
        state["future"] = json!({"anything":true});
        parse("0123456789abcdef", &checked_envelope(state)).unwrap();
        state["history"] = Value::Null;
        state.as_object_mut().unwrap().remove("read_only");
        state["READ_ONLY"] = json!(true);
        let restored = parse("0123456789abcdef", &checked_envelope(state)).unwrap();
        assert_eq!(restored["read_only"], true);
        assert!(restored["history"].is_null());
    }

    #[test]
    fn missing_private_directory_uses_owned_filesystem_error() {
        let root = tempfile::tempdir().unwrap();
        assert_eq!(
            private(&root.path().join("missing"), false).unwrap_err(),
            "inspect session directory: path does not exist"
        );
    }

    #[test]
    fn interrupted_calls_are_attributed_to_the_root_they_selected() {
        let root = tempfile::tempdir().unwrap();
        let launch = root.path().canonicalize().unwrap();
        let other = launch.join("other");
        let config = json!({"workspace":launch,"provider":"openai","model":"gpt-6.1-sol","checkpoint_enabled":false});
        let mut source = crate::runtime::Session::new(config.clone()).unwrap();
        let selected = json!({"argv":["make"],"cwd":".","workspace":other}).to_string();
        source.history = vec![json!({"kind":"assistant","assistant":{"blocks":[
            {"kind":"tool_call","call":{"call_id":"flight","name":"exec","arguments":selected}},
            {"kind":"tool_call","call":{"call_id":"queued","name":"read_file","arguments":r#"{"path":"x.txt"}"#}}
        ]}})];
        source.state["seen_calls"] = json!({"flight":true,"queued":true});
        let cp = state(&source, "tool", "flight");
        let id = cp["id"].as_str().unwrap();
        let restored = restored(id, parse(id, &envelope(&cp).unwrap()).unwrap());
        let mut session = crate::runtime::Session::new(config).unwrap();
        session.history = restored["history"].as_array().unwrap().clone();
        session.state = restored["state"].clone();
        recover(&mut session).unwrap();
        let flight = &session.history[1]["tool"]["outcome"];
        assert_eq!(flight["code"], "recovery_effect_unknown");
        assert_eq!(flight["workspace"], json!(other));
        assert_eq!(
            session.history[2]["tool"]["outcome"]["workspace"],
            json!(launch)
        );
    }

    #[test]
    fn interrupted_image_generation_is_unknown_and_never_restarted_on_restore() {
        let root = tempfile::tempdir().unwrap();
        let config = json!({"workspace":root.path(),"provider":"openai","model":"gpt-6.1-sol","checkpoint_enabled":false});
        let mut source = crate::runtime::Session::new(config.clone()).unwrap();
        source.history = vec![json!({"kind":"assistant","assistant":{"blocks":[
            {"kind":"tool_call","call":{"call_id":"flight","name":"generate_image","arguments":r#"{"prompt":"create","output_path":"flight.png"}"#}},
            {"kind":"tool_call","call":{"call_id":"queued","name":"generate_image","arguments":r#"{"prompt":"create","output_path":"queued.png"}"#}}
        ]}})];
        source.state["seen_calls"] = json!({"flight":true,"queued":true});
        let cp = state(&source, "tool", "flight");
        let id = cp["id"].as_str().unwrap();
        let restored = restored(id, parse(id, &envelope(&cp).unwrap()).unwrap());
        let mut session = crate::runtime::Session::new(config).unwrap();
        session.history = restored["history"].as_array().unwrap().clone();
        session.state = restored["state"].clone();
        let message = recover(&mut session).unwrap();
        assert!(message.contains("unknown effects"));
        assert!(message.contains("no pending model request or tool was restarted"));
        assert_eq!(session.history.len(), 3);
        let flight = &session.history[1]["tool"];
        assert_eq!(flight["name"], "generate_image");
        assert_eq!(flight["outcome"]["code"], "recovery_effect_unknown");
        assert_eq!(flight["outcome"]["effect"], "unknown");
        assert_eq!(
            session.history[2]["tool"]["outcome"]["code"],
            "not_executed"
        );
        assert_eq!(session.history[2]["tool"]["outcome"]["effect"], "none");
        assert!(!root.path().join("flight.png").exists());
        assert!(!root.path().join("queued.png").exists());
        assert!(recover(&mut session).unwrap().is_empty());
        assert_eq!(session.history.len(), 3);
    }

    #[test]
    fn settled_checkpoint_recovers_an_undelivered_job_once_without_reattaching() {
        let root = tempfile::tempdir().unwrap();
        let workspace = root.path().canonicalize().unwrap();
        let config = json!({"workspace":workspace,"provider":"openai","model":"test","background_exec":true,"checkpoint_enabled":false});
        let mut source = crate::runtime::Session::new(config.clone()).unwrap();
        let started = crate::tools::execute(
            &mut source.tools,
            &config,
            "exec",
            r#"{"cwd":".","argv":["echo","private output"],"background":true}"#,
        )
        .unwrap();
        assert_eq!(started["ok"], true, "{started}");
        let job = &started["data"]["id"];
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(5);
        while source
            .tools
            .jobs
            .inspect(&json!({"operation":"status","id":job}))["data"]["state"]
            != "completed"
        {
            assert!(std::time::Instant::now() < deadline, "job did not complete");
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
        for phase in ["idle", "terminal"] {
            let cp = state(&source, phase, "");
            let id = cp["id"].as_str().unwrap();
            assert_eq!(
                cp["outstanding_jobs"],
                json!([{"id":job,"workspace":workspace}])
            );
            let loaded = restored(id, parse(id, &envelope(&cp).unwrap()).unwrap());
            let mut resume_config = loaded["config"].clone();
            resume_config["checkpoint_enabled"] = json!(false);
            let mut session = crate::runtime::Session::new(resume_config).unwrap();
            session.state = loaded["state"].clone();
            session.state["blocked"] = json!("unrelated block");
            assert!(recover(&mut session)
                .unwrap()
                .contains("effects are unknown"));
            assert_eq!(session.state["blocked"], "unrelated block");
            assert_eq!(session.state["phase"], phase);
            assert!(!session.tools.jobs.pending());
            let next = state(&session, phase, "");
            assert!(next.get("outstanding_jobs").is_none());
            let saved = parse(id, &envelope(&next).unwrap()).unwrap();
            assert_eq!(saved["history"].as_array().unwrap().len(), 1);
            let entry = &saved["history"][0]["user"];
            assert_eq!(entry["source"], "exec_job");
            assert_eq!(entry["job_effect"], "unknown");
            let (_, data) = entry["text"].as_str().unwrap().split_once('\n').unwrap();
            let observed: Value = serde_json::from_str(data).unwrap();
            assert_eq!(
                observed,
                json!({"job_id":job,"workspace":workspace,"code":"recovery_effect_unknown","effect":"unknown"})
            );
            assert!(recover(&mut session).unwrap().is_empty());
        }
        assert_eq!(source.tools.jobs.take_completed().len(), 1);
        assert!(state(&source, "terminal", "")
            .get("outstanding_jobs")
            .is_none());
    }

    #[test]
    fn image_history_and_handoff_roundtrip_without_opening_the_blob_store() {
        let preview = json!({"sha256":"a".repeat(64),"mime_type":"image/png","width":1,"height":1,"size_bytes":64});
        let mut original = cp();
        original["history"][0]["user"]["images"] = json!([preview]);
        original["handoff"] = json!({"text":"prior image","entries":1,"images":[preview]});
        let bytes = envelope(&original).unwrap();
        let decoded = parse("0123456789abcdef", &bytes).unwrap();
        assert_eq!(decoded["history"][0]["user"]["images"], json!([preview]));
        assert_eq!(decoded["handoff"]["images"], json!([preview]));
        assert_eq!(
            crate::image_context::references(decoded["history"].as_array().unwrap()),
            vec![preview]
        );
        assert_eq!(envelope(&decoded).unwrap(), bytes);
        assert!(!String::from_utf8(envelope(&cp()).unwrap())
            .unwrap()
            .contains("\"images\""));
    }

    #[test]
    fn origin_survives_save_and_restore_and_is_absent_when_unset() {
        let root = tempfile::tempdir().unwrap();
        let config = json!({"workspace":root.path(),"provider":"openai","model":"gpt-6.1-sol","checkpoint_enabled":false});
        let plain = state(
            &crate::runtime::Session::new(config.clone()).unwrap(),
            "idle",
            "",
        );
        assert!(plain.get("origin").is_none());
        let mut labelled = config;
        labelled["origin"] = json!("covalent");
        let cp = state(&crate::runtime::Session::new(labelled).unwrap(), "idle", "");
        let id = cp["id"].as_str().unwrap();
        let saved = restored(id, parse(id, &envelope(&cp).unwrap()).unwrap());
        assert_eq!(saved["config"]["origin"], "covalent");
    }

    #[test]
    fn canonical_envelope_roundtrips_and_encodes_raw() {
        let original = cp();
        let bytes = envelope(&original).unwrap();
        let text = std::str::from_utf8(&bytes).unwrap();
        assert!(!text.ends_with('\n'));
        assert!(text.contains("<hello>"));
        assert!(text.contains("eyJraW5kIjoid29ya3NwYWNlX3N0YXRlIn0="));
        let restored = parse("0123456789abcdef", &bytes).unwrap();
        assert_eq!(
            crate::raw::parse(&restored["history"][0]["user"]["workspace"]).unwrap(),
            original["history"][0]["user"]["workspace"]
        );
        assert_eq!(envelope(&restored).unwrap(), bytes);
    }
    #[test]
    fn corrupt_checksum_is_not_accepted() {
        let bytes = envelope(&cp()).unwrap();
        let text = String::from_utf8(bytes)
            .unwrap()
            .replace("<hello>", "<other>");
        assert!(parse("0123456789abcdef", text.as_bytes())
            .unwrap_err()
            .ends_with("checkpoint checksum mismatch"));
    }
    #[test]
    fn imported_raw_json_retains_whitespace_and_opaque_bytes() {
        let mut persisted = cp();
        let bytes = b"{ \"kind\" : \"workspace_state\", \"opaque\":\"\xff\" }";
        persisted["history"][0]["user"]["workspace"] = json!(STANDARD.encode(bytes));
        let mut normalized = persisted.clone();
        convert_raw(&mut normalized, true).unwrap();
        let encoded = envelope(&normalized).unwrap();
        let envelope: Value = serde_json::from_slice(&encoded).unwrap();
        assert_eq!(
            envelope["state"]["history"][0]["user"]["workspace"],
            STANDARD.encode(bytes)
        );
    }

    #[test]
    fn opaque_native_item_survives_checkpoint_and_next_provider_request() {
        let native = b"{ \"type\" : \"reasoning\", \"id\":\"\\u0061\", \"n\":1e+02, \"n\":-0.0, \"opaque\":\"\xff\xfe\" }";
        let mut original = cp();
        original["history"].as_array_mut().unwrap().push(json!({"kind":"assistant","assistant":{"blocks":[],"native":{"provider":"openai.responses","items":[crate::raw::new(native)]},"usage":crate::types::usage_zero(true)}}));
        let saved = envelope(&original).unwrap();
        let persisted: Value = serde_json::from_slice(&saved).unwrap();
        assert_eq!(
            persisted["state"]["history"][1]["assistant"]["native"]["items"][0],
            STANDARD.encode(native)
        );
        assert!(!saved
            .windows(b"__reagent_raw_json_v1".len())
            .any(|w| w == b"__reagent_raw_json_v1"));
        let restored = parse("0123456789abcdef", &saved).unwrap();
        assert_eq!(
            crate::raw::bytes(&restored["history"][1]["assistant"]["native"]["items"][0]).unwrap(),
            native
        );
        assert_eq!(envelope(&restored).unwrap(), saved);
        let request = crate::context::build_context(
            &json!({"provider":"openai","model":"gpt-5"}),
            json!({}),
            restored["history"].as_array().unwrap(),
            json!([]),
        );
        let body = crate::openai::encode_request(&request, false).unwrap();
        assert_eq!(crate::raw::bytes(&body["input"][2]).unwrap(), native);
        let wire = crate::types::json_bytes(&body);
        let compact = b"{\"type\":\"reasoning\",\"id\":\"\\u0061\",\"n\":1e+02,\"n\":-0.0,\"opaque\":\"\xff\xfe\"}";
        assert!(wire.windows(compact.len()).any(|w| w == compact));
        assert!(!wire
            .windows(b"__reagent_raw_json_v1".len())
            .any(|w| w == b"__reagent_raw_json_v1"));
    }

    #[test]
    fn exec_evidence_survives_checkpoint_and_controls_the_resumed_view() {
        let stdout: String = (0..128)
            .map(|i| format!("PASS case-{i:05} expected=5 actual=5 repeated verification record for this fixture\n"))
            .collect();
        for evidence in [Some(false), Some(true), None] {
            let mut data = json!({"argv":["check"],"exit_code":0,"signal":null,"termination_reason":null,
                "stdout":stdout,"stderr":"","stdout_truncated":false,"stderr_truncated":false,
                "output_may_be_incomplete":false,"encoding_replaced":false});
            if let Some(evidence) = evidence {
                data["read_evidence"] = json!(evidence);
            }
            let bytes = crate::types::json_bytes(&data);
            let mut original = cp();
            original["seen"]["c"] = json!(true);
            original["history"].as_array_mut().unwrap().extend([
                json!({"kind":"assistant","assistant":{"blocks":[{"kind":"tool_call","call":{"call_id":"c","name":"exec","arguments":"{}"}}]}}),
                json!({"kind":"tool","tool":{"call_id":"c","name":"exec","outcome":{"ok":true,"code":"ok","message":"",
                "data":crate::raw::new(&bytes),"truncated":false,"effect":"none"}}})
            ]);
            let saved = envelope(&original).unwrap();
            let restored = parse("0123456789abcdef", &saved).unwrap();
            let entry = &restored["history"][2];
            assert_eq!(
                crate::raw::bytes(&entry["tool"]["outcome"]["data"]).unwrap(),
                bytes
            );
            let request = crate::context::build_context(
                &json!({}),
                json!({}),
                restored["history"].as_array().unwrap(),
                json!([]),
            );
            let data = &request["history"][2]["tool"]["outcome"]["data"];
            assert!(data.get("read_evidence").is_none());
            let visible = data["stdout"].as_str().unwrap();
            assert_eq!(
                visible.contains("repetitive passing records omitted"),
                evidence == Some(false)
            );
            if evidence != Some(false) {
                assert_eq!(visible, stdout);
            }
        }
    }

    #[test]
    fn all_raw_checkpoint_fields_preserve_original_bytes_without_sidecars() {
        let bytes = b" { \"text\" : \"\\u003c\xff\", \"n\":1.00e+02 } ";
        let wrapped = crate::raw::new(bytes);
        let mut original = cp();
        original["history"][0]["user"]["workspace"] = wrapped.clone();
        original["history"][0]["user"]["roster"] = wrapped.clone();
        original["history"].as_array_mut().unwrap().push(json!({"kind":"tool","tool":{"call_id":"c","name":"read_file","outcome":{"ok":true,"code":"ok","message":"","data":wrapped,"truncated":false,"effect":"none"}}}));
        original["pending_submission"] =
            json!({"text":"pending","workspace":wrapped,"roster":wrapped});
        original["gc_state"]["inherited"] = json!({"c":{"ok":true,"code":"ok","message":"","data":wrapped,"truncated":false,"effect":"none"}});
        let mut persisted = original.clone();
        convert_raw(&mut persisted, false).unwrap();
        for path in [
            "/history/0/user/workspace",
            "/history/0/user/roster",
            "/history/1/tool/outcome/data",
            "/pending_submission/workspace",
            "/pending_submission/roster",
            "/gc_state/inherited/c/data",
        ] {
            assert_eq!(
                persisted.pointer(path).unwrap(),
                &json!(STANDARD.encode(bytes)),
                "{path}"
            );
        }
        convert_raw(&mut persisted, true).unwrap();
        assert_eq!(persisted, original);
    }

    #[test]
    fn restored_host_tools_are_declared_again_but_not_to_agents() {
        let mut original = cp();
        original["host_tools"] = json!([{"name":"session_list","description":"List coding Sessions.","input_schema":{"type":"object"},"read_only":true}]);
        original["last_status"] = json!("cancelled");
        let saved = restored("0123456789abcdef", original);
        assert_eq!(saved["state"]["last_status"], "cancelled");
        let declared = |config: &Value| {
            crate::tools::specs(config)
                .as_array()
                .unwrap()
                .iter()
                .any(|tool| tool["name"] == "session_list" && tool["effect"] == "read")
        };
        assert!(declared(&saved["config"]));
        let mut agent = saved["config"].clone();
        agent["agent"] = json!(true);
        assert!(!declared(&agent));
    }

    #[test]
    fn restored_settings_redeclare_recall_and_rebuild_legacy_request_count() {
        let mut original = cp();
        original["context_gc"] = json!(true);
        original["read_only"] = json!(true);
        original["agents"] = json!(true);
        original["history"].as_array_mut().unwrap().extend([
            json!({"kind":"assistant","assistant":{"blocks":[]}}),
            json!({"kind":"assistant","assistant":{"blocks":[]}}),
        ]);
        let saved = restored("0123456789abcdef", original);
        assert_eq!(saved["config"]["context_gc"], true);
        assert_eq!(saved["config"]["checkpoint_enabled"], true);
        assert_eq!(saved["state"]["gc_requests"], 2);
        assert!(crate::tools::specs(&saved["config"])
            .as_array()
            .unwrap()
            .iter()
            .any(|tool| tool["name"] == "recall"));
    }

    #[test]
    fn agent_checkpoint_records_use_declaration_order_and_omit_empty_fields() {
        let mut original = cp();
        let record = json!({"state":"idle","name":"worker","id":"t1","parent_id":"root","task":"inspect","steps":0,"cost":crate::types::usage_zero(true),"authority":"","effects_unknown":false,"depth":1});
        original["agent_roster"] = json!([record]);
        original["agent_subtree"] = json!({"accounting_complete":true,"total_agents":1,"total_cost":crate::types::usage_zero(true),"threads":[record]});
        let persisted: Value = serde_json::from_slice(&envelope(&original).unwrap()).unwrap();
        let roster = &persisted["state"]["agent_roster"][0];
        assert_eq!(
            crate::types::json_string(roster),
            r#"{"id":"t1","parent_id":"root","kind":"task","name":"worker","state":"idle","task":"inspect","steps":0,"cost":{"known":true,"input_tokens":0,"cached_input_tokens":0,"output_tokens":0,"reasoning_tokens":0}}"#
        );
        let observation = &persisted["state"]["agent_subtree"]["threads"][0];
        assert_eq!(
            observation.as_object().unwrap().keys().last().unwrap(),
            "depth"
        );
        assert_eq!(
            persisted["state"]["agent_subtree"]
                .as_object()
                .unwrap()
                .keys()
                .map(String::as_str)
                .collect::<Vec<_>>(),
            [
                "threads",
                "total_cost",
                "total_agents",
                "accounting_complete"
            ]
        );
    }

    #[test]
    fn agent_kinds_and_lifetime_accounting_survive_save_load_and_recovery() {
        const CHILD: &str = "REAGENT_CHECKPOINT_AGENT_KINDS_TEST";
        if let Some(root) = std::env::var_os(CHILD) {
            let root = std::path::PathBuf::from(root);
            let script = root.join("script.json");
            fs::write(&script, r#"[{"blocks":[{"kind":"text","text":"unused"}]}]"#).unwrap();
            let mut session = crate::runtime::Session::new(json!({"session_id":"0123456789abcdef","provider":"scripted","model":"scripted","scripted":script,"workspace":root,"checkpoint_enabled":true,"agents":true,"agent_questions":true})).unwrap();
            session.config["provider"] = json!("openai");
            session.config["model"] = json!("gpt-6-sol");
            session.config["scripted"] = json!("");
            let records: Vec<Value> = ["task", "teammate", "task", "teammate"]
                .into_iter()
                .enumerate()
                .map(|(index, kind)| {
                    let mut cost = crate::types::usage_zero(true);
                    cost["input_tokens"] = json!((index + 1) * 11);
                    json!({"id":format!("t{}", index + 1),"parent_id":"root","kind":kind,"name":format!("worker-{}", index + 1),"state":if index < 2 {"idle"} else {"dismissed"},"steps":index + 1,"cost":cost,"depth":1})
                })
                .collect();
            session.state["phase"] = json!("idle");
            let mut roster = records[..2].to_vec();
            for record in &mut roster {
                record.as_object_mut().unwrap().remove("depth");
            }
            session.state["agent_roster"] = json!(roster);
            session.state["agent_subtree"] = json!({"threads":records,"accounting_complete":true});
            crate::agents::restore(&session);
            let expected = crate::agents::snapshot(&session);
            assert_eq!(expected.0.as_array().unwrap().len(), 2);
            assert_eq!(expected.1["total_agents"], 4);
            assert_eq!(expected.1["total_cost"]["input_tokens"], 110);
            assert_eq!(expected.1["accounting_complete"], true);
            save(&mut session, "idle", "").unwrap();
            close("0123456789abcdef");
            let saved = load("0123456789abcdef").unwrap();
            assert_eq!(saved["config"]["agent_questions"], true);
            assert_eq!(saved["state"]["agent_roster"], expected.0);
            assert_eq!(saved["state"]["agent_subtree"], expected.1);
            for (index, kind) in ["task", "teammate", "task", "teammate"]
                .into_iter()
                .enumerate()
            {
                assert_eq!(
                    saved["state"]["agent_subtree"]["threads"][index]["kind"],
                    kind
                );
            }
            crate::agents::retire(&session);
            session.config = saved["config"].clone();
            session.state = saved["state"].clone();
            session.history = saved["history"].as_array().cloned().unwrap_or_default();
            assert_eq!(recover(&mut session).unwrap(), "");
            assert_eq!(crate::agents::snapshot(&session), expected);
            session.config["agent_questions"] = json!(false);
            save(&mut session, "idle", "").unwrap();
            let saved_again = load("0123456789abcdef").unwrap();
            assert!(saved_again["config"].get("agent_questions").is_none());
            assert_eq!(saved_again["state"]["agent_subtree"], expected.1);

            let path = directory("0123456789abcdef")
                .unwrap()
                .join("checkpoint.json");
            let mut legacy: Value = serde_json::from_slice(&fs::read(&path).unwrap()).unwrap();
            for path in ["/agent_roster", "/agent_subtree/threads"] {
                for record in legacy["state"]
                    .pointer_mut(path)
                    .unwrap()
                    .as_array_mut()
                    .unwrap()
                {
                    record.as_object_mut().unwrap().remove("kind");
                }
            }
            fs::write(path, checked_envelope(&legacy["state"])).unwrap();
            let legacy = load("0123456789abcdef").unwrap();
            for path in ["/agent_roster", "/agent_subtree/threads"] {
                for record in legacy["state"].pointer(path).unwrap().as_array().unwrap() {
                    assert_eq!(record["kind"], "task");
                }
            }
            assert_eq!(legacy["state"]["agent_subtree"]["total_agents"], 4);
            assert_eq!(
                legacy["state"]["agent_subtree"]["total_cost"],
                expected.1["total_cost"]
            );
            crate::agents::retire(&session);
            close("0123456789abcdef");
            return;
        }
        let root = tempfile::tempdir().unwrap();
        let result = std::process::Command::new(std::env::current_exe().unwrap())
            .args(["--exact", "checkpoint::tests::agent_kinds_and_lifetime_accounting_survive_save_load_and_recovery", "--nocapture"])
            .env(CHILD, root.path())
            .env("XDG_CACHE_HOME", root.path().join("cache"))
            .env("HOME", root.path())
            .output()
            .unwrap();
        assert!(
            result.status.success(),
            "{}{}",
            String::from_utf8_lossy(&result.stdout),
            String::from_utf8_lossy(&result.stderr)
        );
    }

    #[test]
    fn idle_restore_is_atomically_rewritten_without_another_model_request() {
        use std::os::unix::fs::MetadataExt;
        const CHILD: &str = "REAGENT_CHECKPOINT_REWRITE_TEST";
        if let Some(root) = std::env::var_os(CHILD) {
            let root = std::path::PathBuf::from(root);
            let script = root.join("script.json");
            std::fs::write(&script, r#"[{"blocks":[{"kind":"text","text":"unused"}]}]"#).unwrap();
            let mut session = crate::runtime::Session::new(json!({"session_id":"0123456789abcdef","provider":"scripted","model":"scripted","scripted":script,"workspace":root,"checkpoint_enabled":true,"context_gc":true})).unwrap();
            session.config["provider"] = json!("openai");
            session.config["model"] = json!("gpt-6-sol");
            session.config["scripted"] = json!("");
            save(&mut session, "idle", "").unwrap();
            let path = directory("0123456789abcdef")
                .unwrap()
                .join("checkpoint.json");
            let mut imported = state(&session, "idle", "");
            imported["history"] = json!([]);
            std::fs::write(&path, envelope(&imported).unwrap()).unwrap();
            let old = std::fs::metadata(&path).unwrap().ino();
            close("0123456789abcdef");
            let saved = load("0123456789abcdef").unwrap();
            session.config = saved["config"].clone();
            session.state = saved["state"].clone();
            session.history = saved["history"].as_array().cloned().unwrap_or_default();
            assert_eq!(recover(&mut session).unwrap(), "");
            save(&mut session, "idle", "").unwrap();
            assert_ne!(std::fs::metadata(&path).unwrap().ino(), old);
            let rewritten: Value = serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
            assert_eq!(rewritten["state"]["history"], json!([]));
            assert_eq!(
                std::fs::metadata(&path).unwrap().permissions().mode() & 0o777,
                0o600
            );
            let previous = std::fs::read(&path).unwrap();
            let previous_inode = std::fs::metadata(&path).unwrap().ino();
            CLOSE_ERROR.with(|fault| fault.set(Some(libc::EIO)));
            assert_eq!(
                save(&mut session, "terminal", "").unwrap_err(),
                format!(
                    "save session 0123456789abcdef: close checkpoint: {}",
                    crate::errors::stable_io(&std::io::Error::from_raw_os_error(libc::EIO))
                )
            );
            assert_eq!(std::fs::read(&path).unwrap(), previous);
            assert_eq!(std::fs::metadata(&path).unwrap().ino(), previous_inode);
            assert!(!std::fs::read_dir(path.parent().unwrap())
                .unwrap()
                .any(|entry| {
                    entry
                        .unwrap()
                        .file_name()
                        .to_string_lossy()
                        .starts_with(".checkpoint-")
                }));
            save(&mut session, "terminal", "").unwrap();
            assert_eq!(
                load("0123456789abcdef").unwrap()["checkpoint"]["phase"],
                "terminal"
            );
            for (pointer, invalid) in [
                ("/read_only", json!("true")),
                ("/plan", json!(1)),
                ("/max_steps", json!("5")),
                ("/max_tool_calls", json!(1.5)),
                ("/model_retry_window", json!(true)),
                ("/context_window_tokens", json!(9223372036854775808u64)),
                ("/history", json!({})),
                ("/history", json!(false)),
                ("/history", json!([{"kind":"user","user":{"text":7}}])),
                ("/history", json!([{"kind":"assistant","assistant":true}])),
                (
                    "/history",
                    json!([{"kind":"assistant","assistant":{"blocks":{}}}]),
                ),
                (
                    "/history",
                    json!([{"kind":"assistant","assistant":{"blocks":[{"kind":"text","text":true}]}}]),
                ),
                (
                    "/history",
                    json!([{"kind":"assistant","assistant":{"native":{"provider":false}}}]),
                ),
                (
                    "/history",
                    json!([{"kind":"assistant","assistant":{"usage":{"known":"true"}}}]),
                ),
                (
                    "/history",
                    json!([{"kind":"assistant","assistant":{"usage":{"input_tokens":1.5}}}]),
                ),
                ("/usage", json!([])),
                ("/usage", json!({"output_tokens":"1"})),
                ("/seen", json!({"c":"true"})),
                ("/gc_state", json!({"paths":{"c":1}})),
                ("/pending_submission", json!([])),
                ("/first_message", json!(17)),
                ("/prompt", json!({"text":true})),
                ("/agent_roster", json!([{"steps":"1"}])),
                ("/agent_roster", json!([{"kind":true}])),
                ("/agent_subtree", json!({"threads":[{"kind":1}]})),
            ] {
                let mut malformed = rewritten["state"].clone();
                malformed
                    .as_object_mut()
                    .unwrap()
                    .insert(pointer[1..].into(), invalid);
                std::fs::write(&path, checked_envelope(&malformed)).unwrap();
                assert_eq!(
                    load("0123456789abcdef").unwrap_err(),
                    "corrupt session 0123456789abcdef: invalid checkpoint state",
                    "{pointer}"
                );
            }
            std::fs::write(&path, LEGACY).unwrap();
            let legacy = load("0123456789abcdef").unwrap();
            session.config = legacy["config"].clone();
            session.state = legacy["state"].clone();
            session.history = legacy["history"].as_array().unwrap().clone();
            save(&mut session, "terminal", "").unwrap();
            let migrated = load("0123456789abcdef").unwrap();
            assert_eq!(migrated["checkpoint"]["version"], 2);
            assert_eq!(migrated["config"]["read_only"], true);
            assert_eq!(
                migrated["config"]["prompt"]["text"],
                "recorded instructions"
            );
            assert_eq!(migrated["history"], legacy["history"]);
            std::fs::remove_file(&path).unwrap();
            std::fs::create_dir(&path).unwrap();
            assert_eq!(
                save(&mut session, "terminal", "").unwrap_err(),
                "save session 0123456789abcdef: replace checkpoint: path already exists"
            );
            assert!(path.is_dir());
            assert!(!std::fs::read_dir(path.parent().unwrap())
                .unwrap()
                .any(|entry| entry
                    .unwrap()
                    .file_name()
                    .to_string_lossy()
                    .starts_with(".checkpoint-")));
            close("0123456789abcdef");
            session.reset();
            assert!(state(&session, "idle", "")["history"].is_null());
            return;
        }
        let root = tempfile::tempdir().unwrap();
        let result = std::process::Command::new(std::env::current_exe().unwrap()).args(["--exact", "checkpoint::tests::idle_restore_is_atomically_rewritten_without_another_model_request", "--nocapture"]).env(CHILD, root.path()).env("XDG_CACHE_HOME", root.path().join("cache")).env("HOME", root.path()).output().unwrap();
        assert!(
            result.status.success(),
            "{}{}",
            String::from_utf8_lossy(&result.stdout),
            String::from_utf8_lossy(&result.stderr)
        );
    }

    const LEGACY: &[u8] = include_bytes!("../testdata/legacy_checkpoint.json");

    fn legacy_envelope(payload: &[u8]) -> Vec<u8> {
        serde_json::to_vec(&json!({"version":1,"id":"0123456789abcdef",
            "state":STANDARD.encode(payload),"sha256":format!("{:x}", Sha256::digest(payload))}))
        .unwrap()
    }

    #[test]
    fn historical_go_gob_restores_and_migrates_opaque_raw_bytes() {
        let cp = parse("0123456789abcdef", LEGACY).unwrap();
        assert_eq!(cp["version"], 1);
        assert_eq!(cp["read_only"], true);
        assert_eq!(cp["max_tool_calls"], 16);
        assert_eq!(cp["model_retry_window"], 1500000000i64);
        assert_eq!(cp["tokens_per_byte"], 0.375);
        assert_eq!(cp["history"].as_array().unwrap().len(), 5);
        assert_eq!(cp["history"][3]["shell"]["exit_code"], -1);
        assert_eq!(cp["history"][4]["summary"]["replaced_entries"], 3);
        assert_eq!(cp["usage"]["input_tokens"], i64::MAX);
        assert_eq!(cp["gc_state"]["dropped"]["c1"]["step"], 2);
        assert_eq!(cp["agent_subtree"]["threads"][0]["id"], "t1");
        assert_eq!(cp["agent_subtree"]["threads"][0]["depth"], 2);
        assert_eq!(cp["agent_subtree"]["threads"][0]["kind"], "task");
        assert_eq!(cp["agent_subtree"]["next_offset"], 3);
        assert_eq!(cp["context_window_tokens"], 0);
        assert_eq!(cp["context_gc_consolidate"], false);
        assert!(cp.get("LegacyTime").is_none());
        let saved = restored("0123456789abcdef", cp.clone());
        assert_eq!(saved["config"]["project_instructions"], "launch project");
        assert_eq!(saved["config"]["prompt"]["text"], "recorded instructions");
        let expected = [0xff, 0, 0xfe];
        assert_eq!(
            crate::raw::bytes(&cp["history"][1]["assistant"]["native"]["items"][1]).unwrap(),
            expected
        );
        let mut next = cp.clone();
        next["version"] = json!(2);
        let bytes = envelope(&next).unwrap();
        let migrated = parse("0123456789abcdef", &bytes).unwrap();
        assert_eq!(migrated["version"], 2);
        for field in ["history", "gc_state", "usage", "prompt"] {
            assert_eq!(migrated[field], cp[field], "{field}");
        }
        let mut expected_subtree = cp["agent_subtree"].clone();
        expected_subtree["threads"][0]
            .as_object_mut()
            .unwrap()
            .remove("trace_path");
        assert_eq!(migrated["agent_subtree"], expected_subtree);
        assert_eq!(
            crate::raw::bytes(&migrated["history"][0]["user"]["workspace"]).unwrap(),
            b" { \"kind\" : \"workspace_state\" } "
        );
    }

    #[test]
    fn original_go_v1_schema_without_later_fields_imports_and_migrates() {
        // The first Go v1 gob type predates the context window and GC tuning fields.
        let original = include_bytes!("../testdata/legacy_checkpoint_original.json");
        let cp = parse("0123456789abcdef", original).unwrap();
        assert_eq!(cp["version"], 1);
        assert_eq!(cp["provider"], "openai");
        assert_eq!(cp["model"], "gpt-6-sol");
        assert_eq!(cp["launch"], "/fixture/workspace");
        assert_eq!(cp["phase"], "idle");
        assert_eq!(cp["context_window_tokens"], 0);
        assert_eq!(cp["context_gc_age_steps"], 0);
        assert_eq!(cp["context_gc_consolidate"], false);
        assert_eq!(cp["history"][0]["user"]["text"], "legacy <&> 界");
        assert!(cp["history"][0]["user"].get("attribution").is_none());
        assert!(cp["history"][0]["user"].get("text_bytes").is_none());
        assert_eq!(
            crate::raw::bytes(&cp["history"][0]["user"]["workspace"]).unwrap(),
            br#" { "date" : "2026-10-14" } "#
        );
        assert_eq!(
            cp["history"][1]["assistant"]["blocks"][0]["text"],
            "recorded reply"
        );
        let native = " { \"type\" : \"reasoning\", \"data\" : \"<&> 界\" } ";
        assert_eq!(
            crate::raw::bytes(&cp["history"][1]["assistant"]["native"]["items"][0]).unwrap(),
            native.as_bytes()
        );
        let mut next = cp.clone();
        next["version"] = json!(2);
        let migrated = parse("0123456789abcdef", &envelope(&next).unwrap()).unwrap();
        assert_eq!(migrated["version"], 2);
        // v2 omits a zero unreported_attempts that v1 import fills in, so compare
        // what must survive rather than the whole history value.
        assert_eq!(migrated["history"][0]["user"], cp["history"][0]["user"]);
        assert_eq!(
            migrated["history"][1]["assistant"]["native"],
            cp["history"][1]["assistant"]["native"]
        );
        assert_eq!(
            restored("0123456789abcdef", migrated)["config"]["model"],
            "gpt-6-sol"
        );
    }

    #[test]
    fn legacy_numeric_byte_arrays_match_base64_and_reject_malformed_payloads() {
        let mut fixture: Value = serde_json::from_slice(LEGACY).unwrap();
        let payload = STANDARD.decode(fixture["state"].as_str().unwrap()).unwrap();
        fixture["state"] = json!(payload);
        let expected = parse("0123456789abcdef", LEGACY).unwrap();
        assert_eq!(
            parse("0123456789abcdef", &serde_json::to_vec(&fixture).unwrap()).unwrap(),
            expected
        );
        let zero = payload.iter().position(|b| *b == 0).unwrap();
        fixture["state"][zero] = Value::Null; // Go leaves null byte elements zeroed.
        assert_eq!(
            parse("0123456789abcdef", &serde_json::to_vec(&fixture).unwrap()).unwrap(),
            expected
        );
        for malformed in [
            json!([-1]),
            json!([256]),
            json!([1.0]),
            json!(["1"]),
            json!({}),
            json!(true),
        ] {
            fixture["state"] = malformed;
            assert!(
                parse("0123456789abcdef", &serde_json::to_vec(&fixture).unwrap())
                    .unwrap_err()
                    .ends_with("invalid legacy checkpoint payload")
            );
        }
        for empty in [Value::Null, json!([])] {
            fixture["state"] = empty;
            fixture["sha256"] = json!(format!("{:x}", Sha256::digest([])));
            assert!(
                parse("0123456789abcdef", &serde_json::to_vec(&fixture).unwrap())
                    .unwrap_err()
                    .ends_with("invalid legacy checkpoint state")
            );
        }
        let truncated = &payload[..payload.len() - 1];
        fixture["state"] = json!(truncated);
        fixture["sha256"] = json!(format!("{:x}", Sha256::digest(truncated)));
        assert!(
            parse("0123456789abcdef", &serde_json::to_vec(&fixture).unwrap())
                .unwrap_err()
                .ends_with("invalid legacy checkpoint state")
        );
    }

    #[test]
    fn legacy_payload_checksum_and_bounded_gob_failures() {
        let fixture: Value = serde_json::from_slice(LEGACY).unwrap();
        let payload = STANDARD.decode(fixture["state"].as_str().unwrap()).unwrap();
        let mut invalid_text = payload.clone();
        let index = invalid_text
            .windows(6)
            .position(|v| v == b"\x05hello")
            .unwrap();
        invalid_text[index + 4..index + 6].copy_from_slice(&[0xe2, 0x82]);
        let cp = parse("0123456789abcdef", &legacy_envelope(&invalid_text)).unwrap();
        assert_eq!(
            crate::raw::string_bytes(&cp["history"][0]["user"]["text"]).unwrap(),
            b"hel\xe2\x82"
        );
        let history = cp["history"].as_array().unwrap();
        let request = crate::context::build_context(
            &json!({"provider":"openai","model":"gpt-5"}),
            json!({}),
            &history[..1],
            json!([]),
        );
        let body = crate::openai::encode_request(&request, false).unwrap();
        let quoted = br#""hel\ufffd\ufffd""#;
        let wire = crate::types::json_bytes(&body);
        assert!(wire.windows(quoted.len()).any(|w| w == quoted));
        let cache_request = json!({"model":"m","instructions":"i","history":[
            {"kind":"user","user":{"text":cp["history"][0]["user"]["text"]}}
        ]});
        let mut hash = Sha256::new();
        hash.update(b"m\0i\0");
        hash.update(br#"{"kind":"user","user":{"text":"hel\ufffd\ufffd"}}"#);
        assert_eq!(
            crate::openai::cache_key(&cache_request),
            format!("{:x}", hash.finalize())[..32]
        );
        let mut next = cp.clone();
        next["version"] = json!(2);
        let migrated = envelope(&next).unwrap();
        assert!(migrated.windows(quoted.len()).any(|w| w == quoted));
        assert_eq!(
            parse("0123456789abcdef", &migrated).unwrap()["history"][0]["user"]["text"],
            "hel\u{fffd}\u{fffd}"
        );
        let marker = b"__reagent_raw_string_v1";
        assert!(!migrated.windows(marker.len()).any(|w| w == marker));
        assert_eq!(
            crate::raw::bytes(&cp["history"][1]["assistant"]["native"]["items"][1]).unwrap(),
            [0xff, 0, 0xfe]
        );
        let mut trailing_bits = fixture.clone();
        let mut encoded = fixture["state"].as_str().unwrap().as_bytes().to_vec();
        assert!(encoded.ends_with(b"AA=="));
        let last = encoded.len() - 3;
        encoded[last] = b'B';
        trailing_bits["state"] = json!(String::from_utf8(encoded).unwrap());
        parse(
            "0123456789abcdef",
            &serde_json::to_vec(&trailing_bits).unwrap(),
        )
        .unwrap();
        let mut bad = fixture.clone();
        bad["state"] = json!("not base64");
        assert!(
            parse("0123456789abcdef", &serde_json::to_vec(&bad).unwrap())
                .unwrap_err()
                .ends_with("invalid legacy checkpoint payload")
        );
        bad["state"] = json!(STANDARD.encode(b"different"));
        assert!(
            parse("0123456789abcdef", &serde_json::to_vec(&bad).unwrap())
                .unwrap_err()
                .ends_with("checkpoint checksum mismatch")
        );
        for cut in (0..payload.len())
            .step_by(31)
            .chain(payload.len() - 12..payload.len())
        {
            assert!(
                parse("0123456789abcdef", &legacy_envelope(&payload[..cut]))
                    .unwrap_err()
                    .ends_with("invalid legacy checkpoint state"),
                "cut {cut}"
            );
        }
        for malformed in [
            vec![0xff, 0xff],
            vec![1, 2],
            vec![2, 127, 0],
            vec![0xf8; 20],
        ] {
            assert!(parse("0123456789abcdef", &legacy_envelope(&malformed))
                .unwrap_err()
                .ends_with("invalid legacy checkpoint state"));
        }
        let mut wrong_type = payload.clone();
        let name = b"ReadOnly";
        let index = wrong_type
            .windows(name.len())
            .position(|v| v == name)
            .unwrap();
        assert_eq!(
            &wrong_type[index + name.len()..index + name.len() + 2],
            &[1, 2]
        );
        wrong_type[index + name.len() + 1] = 12; // string instead of bool in the type declaration.
        assert!(parse("0123456789abcdef", &legacy_envelope(&wrong_type))
            .unwrap_err()
            .ends_with("invalid legacy checkpoint state"));
        let mut unknown = payload.clone();
        unknown[index] = b'r'; // Gob field names, unlike JSON tags, are case-sensitive.
        let cp = parse("0123456789abcdef", &legacy_envelope(&unknown)).unwrap();
        assert_eq!(cp["read_only"], false);
        let first_length = 3 + usize::from(u16::from_be_bytes([payload[1], payload[2]]));
        let duplicate = [&payload[..first_length], payload.as_slice()].concat();
        assert!(parse("0123456789abcdef", &legacy_envelope(&duplicate))
            .unwrap_err()
            .ends_with("invalid legacy checkpoint state"));
        // Mutation smoke checks also guard the parser's non-panicking failure boundary.
        for index in (0..payload.len()).step_by(17) {
            let mut mutated = payload.clone();
            mutated[index] ^= 0xff;
            let _ = parse("0123456789abcdef", &legacy_envelope(&mutated));
        }
        bad["version"] = json!(3);
        assert!(
            parse("0123456789abcdef", &serde_json::to_vec(&bad).unwrap())
                .unwrap_err()
                .ends_with("unsupported checkpoint version 3")
        );
    }
}
