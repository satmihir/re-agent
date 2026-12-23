use crate::{
    errors::{field_error, quote},
    tools::{fail, outcome},
    workspace::Workspace,
};
use serde_json::{json, Value};
use std::{
    collections::{BTreeMap, BTreeSet, HashMap, VecDeque},
    fs,
    os::unix::process::{CommandExt, ExitStatusExt},
    path::{Path, PathBuf},
    process::{Command, Stdio},
    sync::{
        atomic::{AtomicBool, Ordering},
        Mutex, OnceLock,
    },
    thread,
    time::{Duration, Instant},
};

pub(crate) use crate::errors::stable_io as stable;

pub(crate) const LIMIT: usize = 32 << 10;

pub fn spec() -> Value {
    json!({"name":"exec","description":"Run a foreground shell command string, or an explicit argument vector, in a workspace directory. command runs through /bin/sh -c; argv passes arguments literally without a shell. Supply exactly one of command or argv. Captures bounded stdout and stderr and the exit status. To run dependent commands in one call, put the first command's whole argument vector in argv and the commands after it in then, for example argv [\"git\",\"add\",\"a.txt\"] and then [[\"git\",\"commit\",\"-m\",\"Add a\"]]: each runs only if the one before it succeeded, like && in a shell, and every step is reported. Commands run with the host user's authority and may read, write, and use the network. A timed-out command leaves uncertain effects; inspect before retrying. The remaining then commands do not run, but the next model step sees the timeout. Unavailable in read-only mode.","input_schema":{"type":"object","properties":{"command":{"type":"string","description":"Shell command; cannot be combined with argv or then."},"argv":{"type":"array","items":{"type":"string"},"minItems":1,"description":"The first or only command: its executable followed by its literal arguments, such as [\"git\",\"status\"]. Always an array, also when then is given."},"then":{"type":"array","maxItems":7,"items":{"type":"array","items":{"type":"string"},"minItems":1},"description":"Commands to run after argv, each an argument vector like argv, in order and in the same cwd, each only if the previous command exited successfully."},"cwd":{"type":"string","description":"Existing workspace-relative directory; defaults to the workspace root."},"timeout_ms":{"type":"integer","minimum":1,"description":"Milliseconds each command may run. Defaults to 120000; values below 10000 are raised to 10000."}},"additionalProperties":false},"effect":"exec"})
}

pub(crate) fn integer(args: &Value, name: &str, default: i64, min: i64) -> Result<i64, Value> {
    let Some(v) = args.get(name) else {
        return Ok(default);
    };
    if v.is_null() {
        return Err(fail(
            "invalid_arguments",
            &format!("{name} must be omitted rather than null"),
        ));
    }
    let Some(n) = v.as_i64() else {
        return Err(fail(
            "invalid_arguments",
            &format!("{name} must be an integer"),
        ));
    };
    if n < min {
        return Err(fail(
            "invalid_arguments",
            &format!("{name} must be at least {min}"),
        ));
    }
    Ok(n)
}
pub(crate) fn boolean(args: &Value, name: &str) -> Result<bool, Value> {
    let Some(v) = args.get(name) else {
        return Ok(false);
    };
    if v.is_null() {
        return Err(fail(
            "invalid_arguments",
            &format!("{name} must be omitted rather than null"),
        ));
    }
    v.as_bool()
        .ok_or_else(|| fail("invalid_arguments", &format!("{name} must be a boolean")))
}
pub(crate) fn keys(args: &Value, names: &[&str]) -> Result<(), Value> {
    let Some(map) = args.as_object() else {
        return Err(fail(
            "invalid_arguments",
            "arguments must be one JSON object",
        ));
    };
    for key in map.keys() {
        if !names.contains(&key.as_str()) {
            return Err(fail(
                "invalid_arguments",
                &format!("unknown field {}", quote(key)),
            ));
        }
    }
    Ok(())
}
pub(crate) fn attributed(mut value: Value, root: &Path) -> Value {
    value["workspace"] = json!(root.to_string_lossy());
    value
}

/// execute runs a foreground command without transient terminal output.
pub fn execute(workspace: &mut Workspace, config: &Value, args: &Value) -> Result<Value, String> {
    execute_in_region(workspace, config, args, None)
}

/// execute_in_region runs commands with an optional display-only incremental output tail.
pub fn execute_in_region(
    workspace: &mut Workspace,
    config: &Value,
    args: &Value,
    region: Option<&crate::terminal::RegionHandle>,
) -> Result<Value, String> {
    let prepared = match prepare_exec(workspace, args, 120_000) {
        Ok(prepared) => prepared,
        Err(v) => return Ok(v),
    };
    let (dir, commands) = (prepared.dir.clone(), prepared.commands.clone());
    let mut outcome =
        prepared.execute(config, &crate::cancellation::token(config), region, None)?;
    outcome["read_evidence"] = json!(remember_shown(workspace, &dir, &commands, &outcome));
    Ok(outcome)
}

/// remember_shown records as read each workspace file a command named whose whole content its
/// output shows, as `cat` or `cat -n` print it, so an edit after a shell read is not refused.
fn remember_shown(
    workspace: &mut Workspace,
    dir: &Path,
    commands: &[Vec<String>],
    outcome: &Value,
) -> bool {
    let mut output = String::new();
    collect_stdout(outcome, &mut output);
    if output.is_empty() {
        return false;
    }
    let mut remembered = false;
    let mut named = vec![];
    for word in commands.iter().flatten() {
        named.extend(expand(dir, word));
        for token in shell_words(word) {
            named.extend(expand(dir, &token));
        }
    }
    named.sort();
    named.dedup();
    for path in named.into_iter().take(64) {
        let Ok(canonical) = std::fs::canonicalize(&path) else {
            continue;
        };
        if !canonical.starts_with(&workspace.root) || !canonical.is_file() {
            continue;
        }
        let Ok(bytes) = std::fs::read(&canonical) else {
            continue;
        };
        let Ok(text) = std::str::from_utf8(&bytes) else {
            continue;
        };
        if text.is_empty() || bytes.len() > 1 << 20 {
            continue;
        }
        let numbered = || {
            text.lines()
                .enumerate()
                .all(|(i, line)| output.contains(&format!("{:>6}\t{line}", i + 1)))
        };
        if output.contains(text) || numbered() {
            workspace.remember(&canonical, &crate::workspace::digest(&bytes));
            remembered = true;
        }
    }
    remembered
}

fn collect_stdout(value: &Value, into: &mut String) {
    match value {
        Value::Object(map) => {
            for (key, v) in map {
                match v.as_str() {
                    Some(text) if key == "stdout" => into.push_str(text),
                    _ => collect_stdout(v, into),
                }
            }
        }
        Value::Array(items) => items.iter().for_each(|v| collect_stdout(v, into)),
        _ => {}
    }
}

/// shell_words splits a command line into the words a shell would pass, honouring single and
/// double quotes and backslash escapes, and breaking at whitespace and at `;|&<>()$` and backticks
/// outside quotes. It expands nothing; a word it cannot read is only a file it does not name.
fn shell_words(line: &str) -> Vec<String> {
    let (mut words, mut word, mut quote) = (vec![], String::new(), None::<char>);
    let mut chars = line.chars();
    while let Some(c) = chars.next() {
        match (quote, c) {
            (Some(q), c) if c == q => quote = None,
            (Some('"'), '\\') => match chars.next() {
                Some(n @ ('"' | '\\' | '$' | '`')) => word.push(n),
                Some(n) => {
                    word.push('\\');
                    word.push(n);
                }
                None => word.push('\\'),
            },
            (Some(_), c) => word.push(c),
            (None, '\'' | '"') => quote = Some(c),
            (None, '\\') => word.extend(chars.next()),
            (None, c) if c.is_whitespace() || ";|&<>()$`".contains(c) => {
                if !word.is_empty() {
                    words.push(std::mem::take(&mut word));
                }
            }
            (None, c) => word.push(c),
        }
    }
    if !word.is_empty() {
        words.push(word);
    }
    words
}

/// expand resolves one shell word against the command's directory, with a single `*` in its last
/// component matched against that directory's entries.
fn expand(dir: &Path, token: &str) -> Vec<PathBuf> {
    if token.is_empty() || token.starts_with('-') {
        return vec![];
    }
    let path = dir.join(token);
    let Some(name) = path.file_name().and_then(|n| n.to_str()) else {
        return vec![];
    };
    let Some((prefix, suffix)) = name.split_once('*') else {
        return vec![path];
    };
    if suffix.contains('*')
        || token
            .strip_suffix(name)
            .is_none_or(|head| head.contains('*'))
    {
        return vec![];
    }
    let parent = path.parent().unwrap_or(dir);
    let Ok(entries) = std::fs::read_dir(parent) else {
        return vec![];
    };
    entries
        .filter_map(|e| e.ok())
        .map(|e| e.file_name().to_string_lossy().into_owned())
        .filter(|n| {
            n.len() >= prefix.len() + suffix.len()
                && n.starts_with(prefix)
                && n.ends_with(suffix)
                && !n.starts_with('.')
        })
        .map(|n| parent.join(n))
        .collect()
}

/// repair_argv rewrites the two string-argv slips models make: the argument vector sent as JSON
/// text, and the executable alone in argv with its whole command repeated as then[0]. Other shapes
/// are left for the decoder to refuse.
pub(crate) fn repair_argv(arguments: &str) -> Option<String> {
    let mut args: Value = serde_json::from_str(arguments).ok()?;
    let argv = args.get("argv")?.as_str()?.to_owned();
    if let Ok(Value::Array(list)) = serde_json::from_str::<Value>(&argv) {
        if list.is_empty() || !list.iter().all(Value::is_string) {
            return None;
        }
        args["argv"] = Value::Array(list);
        return Some(args.to_string());
    }
    let then = args.get_mut("then")?.as_array_mut()?;
    if then.first()?.get(0)?.as_str()? != argv {
        return None;
    }
    let first = then.remove(0);
    args["argv"] = first;
    Some(args.to_string())
}

/// A validated exec chain with owned arguments and workspace paths.
#[derive(Debug)]
pub(crate) struct PreparedExec {
    root: PathBuf,
    dir: PathBuf,
    cwd: String,
    commands: Vec<Vec<String>>,
    timeout: u64,
}

/// Normalize the exec interface before applying the shared command validation.
pub(crate) fn prepare_exec(
    workspace: &Workspace,
    args: &Value,
    timeout: i64,
) -> Result<PreparedExec, Value> {
    keys(args, &["argv", "command", "then", "cwd", "timeout_ms"])?;
    let mut normalized = args.clone();
    if let Some(value) = args.get("command") {
        if args.get("argv").is_some() || args.get("then").is_some() {
            return Err(fail(
                "invalid_arguments",
                "command cannot be combined with argv or then",
            ));
        }
        let command = value
            .as_str()
            .filter(|s| !s.trim().is_empty())
            .ok_or_else(|| fail("invalid_arguments", "command must be a nonempty string"))?;
        normalized.as_object_mut().unwrap().remove("command");
        normalized["argv"] = json!(["/bin/sh", "-c", "--", command]);
    }
    if args.get("cwd").is_none() {
        normalized["cwd"] = json!(".");
    }
    prepare(workspace, &normalized, timeout)
}

/// Validate every command and resolve its working directory before admitting the exec.
pub(crate) fn prepare(
    workspace: &Workspace,
    args: &Value,
    default_timeout_ms: i64,
) -> Result<PreparedExec, Value> {
    keys(args, &["argv", "then", "cwd", "timeout_ms"])?;
    if args
        .get("argv")
        .is_some_and(|v| !v.is_array() && !v.is_null())
    {
        return Err(fail("invalid_arguments", "argv must be an array holding the first command's executable and arguments, such as [\"git\",\"fetch\",\"origin\"]; then holds only the commands after it"));
    }
    let parse = |v: &Value, field: &str| -> Result<Vec<String>, Value> {
        if v.is_null() {
            return Ok(vec![]);
        }
        let Some(a) = v.as_array() else {
            return Err(fail("invalid_arguments", &field_error(field)));
        };
        a.iter()
            .map(|s| {
                if s.is_null() {
                    Ok(String::new())
                } else {
                    s.as_str()
                        .map(String::from)
                        .ok_or_else(|| fail("invalid_arguments", &field_error(field)))
                }
            })
            .collect()
    };
    let mut commands = vec![parse(&args["argv"], "argv")?];
    if let Some(v) = args.get("then").filter(|v| !v.is_null()) {
        let Some(a) = v.as_array() else {
            return Err(fail("invalid_arguments", &field_error("then")));
        };
        for v in a {
            commands.push(parse(v, "then")?);
        }
    }
    if args
        .get("cwd")
        .is_some_and(|v| !v.is_string() && !v.is_null())
    {
        return Err(fail("invalid_arguments", &field_error("cwd")));
    }
    let timeout = integer(args, "timeout_ms", default_timeout_ms, 1)?.max(10000) as u64;
    if commands.len() > 8 {
        return Err(fail("invalid_arguments", "then holds at most 7 commands"));
    }
    for a in &commands {
        if a.first().is_none_or(String::is_empty) {
            return Err(fail(
                "invalid_arguments",
                "every command must start with an executable",
            ));
        }
        if a.iter().any(|s| s.contains('\0')) {
            return Err(fail(
                "invalid_arguments",
                "argument vectors must not contain NUL bytes",
            ));
        }
    }
    let cwd = args["cwd"].as_str().unwrap_or("");
    let dir = workspace.resolve(cwd)?;
    match fs::metadata(&dir) {
        Ok(m) if !m.is_dir() => return Err(fail("not_directory", "cwd is not a directory")),
        Err(e) => return Err(os_failure(&e)),
        _ => {}
    }
    Ok(PreparedExec {
        root: workspace.root.clone(),
        dir,
        cwd: cwd.to_owned(),
        commands,
        timeout,
    })
}

impl PreparedExec {
    /// Run the prepared chain with the caller's cancellation token and optional display tails.
    pub(crate) fn execute(
        self,
        config: &Value,
        cancellation: &AtomicBool,
        region: Option<&crate::terminal::RegionHandle>,
        live: Option<&Mutex<ExecTail>>,
    ) -> Result<Value, String> {
        let commands = self.commands;
        let step = |argv: &[String], budget| {
            run(
                &self.root,
                &self.dir,
                &self.cwd,
                argv,
                self.timeout,
                budget,
                cancellation,
                config,
                region,
                live,
            )
        };
        if commands.len() == 1 {
            return step(&commands[0], LIMIT);
        }
        let budget = (LIMIT - 1024) / commands.len();
        let mut steps = vec![];
        let mut effect = "none";
        let mut truncated = false;
        let mut last = Value::Null;
        let mut not_run = vec![];
        for (i, argv) in commands.iter().enumerate() {
            let mut step = step(argv, budget)?;
            steps.push(step["data"].clone());
            truncated |= step["truncated"].as_bool().unwrap_or(false);
            if step["effect"] == "unknown" || (step["effect"] == "applied" && effect == "none") {
                effect = if step["effect"] == "unknown" {
                    "unknown"
                } else {
                    "applied"
                };
            }
            if step["ok"] != true {
                not_run = commands[i + 1..].to_vec();
                let mut message = format!(
                    "step {} of {}: {}",
                    i + 1,
                    commands.len(),
                    step["message"].as_str().unwrap_or("")
                );
                if !not_run.is_empty() {
                    message += &format!("; the {} after it did not run", not_run.len());
                }
                step["message"] = json!(message);
                last = step;
                break;
            }
            last = step;
        }
        let mut data = json!({"steps":steps});
        if !not_run.is_empty() {
            data["not_run"] = json!(not_run);
        }
        let mut result = outcome(
            last["ok"] == true,
            last["code"].as_str().unwrap_or(""),
            last["message"].as_str().unwrap_or(""),
            data,
            effect,
        );
        result["truncated"] = json!(truncated);
        Ok(attributed(result, &self.root))
    }
}

pub(crate) fn withheld(name: &str) -> bool {
    let n = name.to_lowercase();
    n == ".git" || n == ".env" || n.starts_with(".env.")
}
fn os_failure(e: &std::io::Error) -> Value {
    match e.kind() {
        std::io::ErrorKind::NotFound => fail("not_found", "no such path in the workspace"),
        std::io::ErrorKind::PermissionDenied => fail("permission_denied", "path is not readable"),
        _ => fail("io_error", stable(e)),
    }
}

/// A bounded display tail, independent of the captured exec outcome.
#[derive(Clone, Default)]
pub(crate) struct ExecTail {
    lines: VecDeque<ExecTailLine>,
    dirty: bool,
}

#[derive(Clone)]
struct ExecTailLine {
    stream: usize,
    bytes: Vec<u8>,
    complete: bool,
}

impl ExecTail {
    fn push(&mut self, stream: usize, bytes: &[u8]) {
        self.dirty |= !bytes.is_empty();
        for part in bytes.split_inclusive(|byte| *byte == b'\n') {
            let index = self
                .lines
                .iter()
                .rposition(|line| line.stream == stream && !line.complete);
            let index = index.unwrap_or_else(|| {
                self.lines.push_back(ExecTailLine {
                    stream,
                    bytes: Vec::new(),
                    complete: false,
                });
                self.lines.len() - 1
            });
            let line = &mut self.lines[index];
            line.complete = part.last() == Some(&b'\n');
            let part = if line.complete {
                &part[..part.len() - 1]
            } else {
                part
            };
            line.bytes.extend_from_slice(part);
            let excess = line.bytes.len().saturating_sub(4096);
            line.bytes.drain(..excess);
            while self.lines.len() > 5 {
                self.lines.pop_front();
            }
        }
    }

    /// Return up to five recent lines, without rendering a partial UTF-8 suffix.
    pub(crate) fn lines(&self) -> Vec<String> {
        self.lines
            .iter()
            .map(|line| {
                let mut end = line.bytes.len();
                if !line.complete {
                    // Keep a split UTF-8 code point pending until its next read rather than flashing �.
                    for start in (end.saturating_sub(4)..end).rev() {
                        if line.bytes[start] & 0xc0 != 0x80 {
                            if std::str::from_utf8(&line.bytes[start..])
                                .is_err_and(|error| error.error_len().is_none())
                            {
                                end = start;
                            }
                            break;
                        }
                    }
                }
                String::from_utf8_lossy(&line.bytes[..end]).into_owned()
            })
            .collect()
    }
}

#[derive(Default)]
struct Capture {
    head: Vec<u8>,
    tail: Vec<u8>,
    seen: usize,
    omitted: usize,
}
impl Capture {
    fn render(&mut self) -> String {
        if self.omitted == 0 {
            return utf8(&self.head) + &utf8(&self.tail);
        }
        for i in (self.head.len().saturating_sub(4)..self.head.len()).rev() {
            if self.head[i] & 0xc0 != 0x80 {
                if std::str::from_utf8(&self.head[i..]).is_err_and(|e| e.error_len().is_none()) {
                    self.omitted += self.head.len() - i;
                    self.head.truncate(i);
                }
                break;
            }
        }
        while self.tail.first().is_some_and(|b| b & 0xc0 == 0x80) {
            self.tail.remove(0);
            self.omitted += 1;
        }
        format!(
            "{}\n…[{} bytes omitted]…\n{}",
            utf8(&self.head),
            self.omitted,
            utf8(&self.tail)
        )
    }
    fn trim(&mut self, budget: usize) -> String {
        let keep = budget / 2;
        if self.omitted == 0 {
            let text = [self.head.as_slice(), self.tail.as_slice()].concat();
            self.head = text[..keep.min(text.len())].to_vec();
            self.tail = text[self.head.len().max(text.len().saturating_sub(keep))..].to_vec();
            self.omitted = text.len() - self.head.len() - self.tail.len();
        } else {
            if self.head.len() > keep {
                self.omitted += self.head.len() - keep;
                self.head.truncate(keep);
            }
            if self.tail.len() > keep {
                self.omitted += self.tail.len() - keep;
                self.tail.drain(..self.tail.len() - keep);
            }
        }
        self.render()
    }
}
// Go replaces each contiguous run of invalid bytes, rather than each byte.
pub(crate) fn utf8(mut bytes: &[u8]) -> String {
    let mut out = String::new();
    let mut invalid = false;
    while !bytes.is_empty() {
        match std::str::from_utf8(bytes) {
            Ok(s) => {
                out.push_str(s);
                break;
            }
            Err(e) => {
                let n = e.valid_up_to();
                if n > 0 {
                    out.push_str(std::str::from_utf8(&bytes[..n]).unwrap());
                    invalid = false;
                }
                if !invalid {
                    out.push('�');
                }
                invalid = true;
                let skip = e.error_len().unwrap_or(bytes.len() - n);
                bytes = &bytes[n + skip..];
            }
        }
    }
    out
}

fn executable(name: &str) -> (String, Option<&'static str>) {
    if name.contains('/') {
        return (name.to_owned(), None);
    }
    let path = std::env::var_os("PATH").unwrap_or_default();
    if !path.is_empty() {
        for dir in std::env::split_paths(&path) {
            let mut p = PathBuf::new();
            for component in dir.join(name).components() {
                match component {
                    std::path::Component::CurDir => {}
                    std::path::Component::ParentDir => {
                        if p.file_name().is_some_and(|part| part != "..") {
                            p.pop();
                        } else if !p.has_root() {
                            p.push("..");
                        }
                    }
                    _ => p.push(component),
                }
            }
            use std::os::unix::fs::PermissionsExt;
            if !fs::metadata(&p).is_ok_and(|m| m.is_file() && m.permissions().mode() & 0o111 != 0) {
                continue;
            }
            let debug = std::env::var("GODEBUG").unwrap_or_default();
            let allow_dot = debug.split(',').rev().find_map(|entry| {
                let (key, value) = entry.split_once('=')?;
                (key == "execerrdot").then_some(value)
            }) == Some("0");
            let error = (!p.is_absolute() && !allow_dot).then_some("process_start_failed");
            return (p.to_string_lossy().into_owned(), error);
        }
    }
    (name.to_owned(), Some("executable_not_found"))
}
struct ActiveExec {
    workspace: PathBuf,
    notice: Value,
}

static ACTIVE_EXECS: OnceLock<Mutex<HashMap<String, BTreeMap<u64, ActiveExec>>>> = OnceLock::new();

struct ExecRegistration {
    tree: String,
    claim: u64,
}

impl Drop for ExecRegistration {
    fn drop(&mut self) {
        let mut trees = ACTIVE_EXECS.get().unwrap().lock().unwrap();
        if let Some(execs) = trees.get_mut(&self.tree) {
            execs.remove(&self.claim);
            if execs.is_empty() {
                trees.remove(&self.tree);
            }
        }
    }
}

fn start_exec(
    config: &Value,
    root: &Path,
    argv: &[String],
    cwd: &str,
    budget: usize,
) -> (Option<ExecRegistration>, Vec<Value>) {
    let Some(tree) = config["agent_tree_id"]
        .as_str()
        .filter(|id| !id.is_empty())
        .or_else(|| config["session_id"].as_str().filter(|id| !id.is_empty()))
    else {
        // Without a Session or tree ID we cannot safely scope an advisory notice.
        return (None, vec![]);
    };
    let agent = config["agent_id"].as_str().unwrap_or("root");
    let mut notice = json!({"agent_id":agent,"argv":argv,"cwd":cwd});
    bound_notice(&mut notice, 1024);
    let mut trees = ACTIVE_EXECS
        .get_or_init(|| Mutex::new(HashMap::new()))
        .lock()
        .unwrap();
    let execs = trees.entry(tree.to_owned()).or_default();
    // Reserve enough space for each notice's fixed JSON fields and array punctuation.
    let max_count = budget / (2 * 128);
    let mut concurrent: Vec<_> = execs
        .values()
        .filter(|active| root.starts_with(&active.workspace) || active.workspace.starts_with(root))
        .take(max_count + 1)
        .map(|active| active.notice.clone())
        .collect();
    let claim = execs.last_key_value().map_or(0, |(last, _)| last + 1);
    execs.insert(
        claim,
        ActiveExec {
            workspace: root.to_owned(),
            notice,
        },
    );
    drop(trees);

    if concurrent.len() > max_count {
        concurrent.truncate(max_count);
        if let Some(last) = concurrent.last_mut() {
            last["truncated"] = json!(true);
        }
    }
    if !concurrent.is_empty() {
        let limit = 1024.min((budget / 2 - 1) / concurrent.len() - 1);
        for notice in &mut concurrent {
            bound_notice(notice, limit);
        }
    }
    (
        Some(ExecRegistration {
            tree: tree.to_owned(),
            claim,
        }),
        concurrent,
    )
}

fn bound_notice(notice: &mut Value, limit: usize) {
    let truncate = |text: &str, mut count: usize| {
        count = count.min(text.len());
        while !text.is_char_boundary(count) {
            count -= 1;
        }
        text[..count].to_owned()
    };
    let argv = notice["argv"].as_array().unwrap();
    let cwd = notice["cwd"].as_str().unwrap();
    let mut truncated = argv.len() > 8 || cwd.len() > limit;
    let cwd = truncate(cwd, limit);
    let argv: Vec<_> = argv
        .iter()
        .take(8)
        .map(|arg| {
            let arg = arg.as_str().unwrap();
            truncated |= arg.len() > limit;
            truncate(arg, limit)
        })
        .collect();
    notice["argv"] = json!(argv);
    notice["cwd"] = json!(cwd);
    if truncated {
        notice["truncated"] = json!(true);
    }
    while crate::types::json_string(notice).len() > limit {
        notice["truncated"] = json!(true);
        let args = notice["argv"].as_array_mut().unwrap();
        if args.len() > 1 {
            args.truncate(1.max(args.len() / 2));
            continue;
        }
        let arg = notice["argv"][0].as_str().unwrap();
        let cwd = notice["cwd"].as_str().unwrap();
        let agent = notice["agent_id"].as_str().unwrap();
        if agent.len() > cwd.len().max(arg.len()) {
            notice["agent_id"] = json!(truncate(agent, agent.len() / 2));
        } else if cwd.len() > arg.len() {
            notice["cwd"] = json!(truncate(cwd, cwd.len() / 2));
        } else if !arg.is_empty() {
            notice["argv"][0] = json!(truncate(arg, arg.len() / 2));
        } else {
            break;
        }
    }
}

fn run(
    root: &Path,
    dir: &Path,
    cwd: &str,
    argv: &[String],
    timeout: u64,
    budget: usize,
    cancellation: &AtomicBool,
    config: &Value,
    region: Option<&crate::terminal::RegionHandle>,
    live: Option<&Mutex<ExecTail>>,
) -> Result<Value, String> {
    if region.is_some() {
        crate::render::tool_started(
            region,
            &json!({"name":"exec","arguments":json!({"argv":argv,"cwd":cwd}).to_string()}),
        );
    }
    let (resolved, lookup_error) = executable(&argv[0]);
    // A bare relative lookup result must not trigger Rust's second PATH search.
    let launch = if resolved.contains('/') {
        resolved.clone()
    } else {
        format!("./{resolved}")
    };
    let mut command = Command::new(launch);
    command
        .args(&argv[1..])
        .current_dir(dir)
        .env_clear()
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .process_group(0);
    for key in [
        "PATH",
        "HOME",
        "TMPDIR",
        "LANG",
        "LC_ALL",
        "GOROOT",
        "GOPATH",
        "GOCACHE",
        "GOMODCACHE",
    ] {
        if let Some(v) = std::env::var_os(key) {
            command.env(key, v);
        }
    }
    let (_registration, concurrent) = start_exec(config, root, argv, cwd, budget);
    let started = Instant::now();
    let mut data = json!({"argv":argv,"resolved_executable":resolved,"cwd":cwd,"exit_code":null,"signal":null,"stdout":"","stderr":"","stdout_bytes_seen":0,"stderr_bytes_seen":0,"stdout_truncated":false,"stderr_truncated":false,"output_may_be_incomplete":false,"encoding_replaced":false,"duration_ms":0,"timeout_ms":timeout,"termination_reason":null});
    if !concurrent.is_empty() {
        data["concurrent_exec"] = json!(concurrent);
    }
    // LookPath failure precedes cancellation in Go's command construction.
    let missing_executable = lookup_error == Some("executable_not_found");
    if cancellation.load(Ordering::Acquire) && !missing_executable {
        data["duration_ms"] = json!(started.elapsed().as_millis() as u64);
        return Ok(attributed(
            outcome(
                false,
                "cancelled",
                "the run was cancelled before the command started",
                data,
                "none",
            ),
            root,
        ));
    }
    if let Some(code) = lookup_error {
        data["duration_ms"] = json!(started.elapsed().as_millis() as u64);
        let message = if missing_executable {
            format!("no such executable on PATH: {}", argv[0])
        } else {
            "operation failed".to_owned()
        };
        return Ok(attributed(
            outcome(false, code, &message, data, "none"),
            root,
        ));
    }
    let options = crate::process::CaptureOptions {
        streams: crate::process::Streams::Separate,
        limit: Some(LIMIT),
        head_tail: true,
        read_error: crate::process::CaptureReadError::Incomplete,
        input: None,
        deadline: crate::process::CaptureDeadline::At(started + Duration::from_millis(timeout)),
        cancellation: Some(cancellation),
        terminate: Some(terminate_tree),
        deadline_after_exit: false,
        kill_group_on_incomplete: true,
        eof_timeout: Duration::from_secs(1),
    };
    let captured = if region.is_some() || live.is_some() {
        let mut tail = ExecTail::default();
        let mut updated = Instant::now();
        let captured =
            crate::process::capture_with_output(command, options, &mut |stream, bytes| {
                tail.push(stream, bytes);
                if tail.dirty && updated.elapsed() >= Duration::from_millis(100) {
                    // Neither a terminal nor a job-tail reader may delay process control.
                    tail.dirty = false;
                    if let Some(region) = region {
                        if let Ok(mut region) = region.try_lock() {
                            region.set_exec_lines(&tail.lines());
                        } else {
                            tail.dirty = true;
                        }
                    }
                    if let Some(live) = live {
                        if let Ok(mut live) = live.try_lock() {
                            live.clone_from(&tail);
                        } else {
                            tail.dirty = true;
                        }
                    }
                    updated = Instant::now();
                }
            });
        // Capture has finished, so a final job-tail update cannot delay process control.
        if tail.dirty {
            if let Some(live) = live {
                *live.lock().unwrap() = tail;
            }
        }
        captured
    } else {
        crate::process::capture(command, options)
    };
    let captured = match captured {
        Ok(c) => c,
        Err(crate::process::CaptureError::Wait(e)) => {
            return Err(format!("wait for command: {}", stable(&e)))
        }
        Err(crate::process::CaptureError::Start(e)) => {
            let cancelled = cancellation.load(Ordering::Acquire);
            data["duration_ms"] = json!(started.elapsed().as_millis() as u64);
            return Ok(attributed(
                outcome(
                    false,
                    if cancelled {
                        "cancelled"
                    } else {
                        "process_start_failed"
                    },
                    &if cancelled {
                        "the run was cancelled before the command started".to_owned()
                    } else {
                        stable(&e).to_string()
                    },
                    data,
                    "none",
                ),
                root,
            ));
        }
    };
    let status = captured.status;
    let timed_out = captured.timed_out;
    let incomplete = captured.incomplete;
    let cleanup_error = captured.cleanup_error;
    let mut captures = captured.output.map(|output| Capture {
        head: output.head,
        tail: output.tail,
        seen: output.seen,
        omitted: 0,
    });
    if let Some(s) = status {
        data["exit_code"] = s.code().map_or(Value::Null, |c| json!(c));
        data["signal"] = s.signal().map_or(Value::Null, |s| json!(signal_name(s)));
    }
    data["duration_ms"] = json!(started.elapsed().as_millis() as u64);
    data["output_may_be_incomplete"] = json!(incomplete);
    let mut encoding = false;
    for (i, prefix) in ["stdout", "stderr"].iter().enumerate() {
        let c = &mut captures[i];
        let truncated = c.seen > c.head.len() + c.tail.len();
        if truncated {
            c.omitted = c.seen - c.head.len() - c.tail.len();
        }
        if !truncated {
            c.head.append(&mut c.tail);
        }
        let text = c.render();
        encoding |= std::str::from_utf8(&c.head).is_err() || std::str::from_utf8(&c.tail).is_err();
        data[*prefix] = json!(text);
        data[format!("{prefix}_bytes_seen")] = json!(c.seen);
        data[format!("{prefix}_truncated")] = json!(truncated);
    }
    data["encoding_replaced"] = json!(encoding);
    let (code, message, effect) = if captured.cancelled {
        data["termination_reason"] = json!("cancelled");
        (
            "cancelled",
            "the command was cut short by cancellation; its effects are unknown",
            "unknown",
        )
    } else if timed_out {
        data["termination_reason"] = json!("timeout");
        ("timeout","the exec request timed out; its effects are unknown; inspect partial output and workspace before retrying","unknown")
    } else if incomplete {
        (
            "output_wait_failed",
            "a command output pipe did not reach EOF; output and effects are uncertain",
            "unknown",
        )
    } else if status.is_some_and(|s| !s.success()) {
        (
            "command_failed",
            "the command exited with a failure status",
            "applied",
        )
    } else {
        ("ok", "", "applied")
    };
    let message = if let Some(error) = cleanup_error {
        data["cleanup_error"] = json!(stable(&error));
        format!(
            "{message}; descendant cleanup could not be verified: {}",
            stable(&error)
        )
    } else {
        message.to_owned()
    };
    loop {
        let mut result = attributed(
            outcome(code == "ok", code, &message, data.clone(), effect),
            root,
        );
        result["truncated"] =
            json!(data["stdout_truncated"] == true || data["stderr_truncated"] == true);
        if crate::types::json_string(&result).len() <= budget
            || (data["stdout"] == "" && data["stderr"] == "")
        {
            return Ok(result);
        }
        let i = if data["stdout"].as_str().unwrap().len() >= data["stderr"].as_str().unwrap().len()
        {
            0
        } else {
            1
        };
        let p = if i == 0 { "stdout" } else { "stderr" };
        let before = data[p].as_str().unwrap().len();
        let raw_bytes = captures[i].head.len() + captures[i].tail.len();
        let text = captures[i].trim((before / 2).min(raw_bytes / 2));
        data[p] = json!(if text.len() >= before {
            String::new()
        } else {
            text
        });
        data[format!("{p}_truncated")] = json!(true);
    }
}
fn signal_name(signal: i32) -> String {
    match signal {
        libc::SIGKILL => "killed".into(),
        libc::SIGTERM => "terminated".into(),
        libc::SIGINT => "interrupt".into(),
        libc::SIGSEGV => "segmentation fault".into(),
        libc::SIGABRT => "aborted".into(),
        libc::SIGPIPE => "broken pipe".into(),
        libc::SIGHUP => "hangup".into(),
        _ => format!("signal {signal}"),
    }
}
#[cfg(target_os = "linux")]
fn process_snapshot() -> std::io::Result<Vec<(i32, i32, i32)>> {
    process_snapshot_from(Path::new("/proc"))
}

#[cfg(target_os = "linux")]
fn process_snapshot_from(root: &Path) -> std::io::Result<Vec<(i32, i32, i32)>> {
    process_snapshot_with_reader(root, &|path| fs::read_to_string(path))
}

#[cfg(target_os = "linux")]
fn process_snapshot_with_reader(
    root: &Path,
    read_stat: &dyn Fn(&Path) -> std::io::Result<String>,
) -> std::io::Result<Vec<(i32, i32, i32)>> {
    let mut processes = vec![];
    for entry in fs::read_dir(root)? {
        let entry = entry?;
        let Ok(pid) = entry.file_name().to_string_lossy().parse::<i32>() else {
            continue;
        };
        let stat = match read_stat(&entry.path().join("stat")) {
            Ok(stat) => stat,
            Err(error)
                if error.kind() == std::io::ErrorKind::NotFound
                    || error.raw_os_error() == Some(libc::ESRCH) =>
            {
                continue;
            }
            Err(error) => return Err(error),
        };
        let invalid =
            || std::io::Error::new(std::io::ErrorKind::InvalidData, "invalid process snapshot");
        let (_, tail) = stat.rsplit_once(')').ok_or_else(invalid)?;
        let fields: Vec<_> = tail.split_whitespace().collect();
        if fields.len() < 3 {
            return Err(invalid());
        }
        let ppid = fields[1].parse().map_err(|_| invalid())?;
        let pgid = fields[2].parse().map_err(|_| invalid())?;
        processes.push((pid, ppid, pgid));
    }
    Ok(processes)
}

#[cfg(not(target_os = "linux"))]
fn process_snapshot() -> std::io::Result<Vec<(i32, i32, i32)>> {
    use std::{io::Read, os::fd::AsRawFd};
    // Unlike /proc, ps is available on Darwin. Bound it independently of exec's timeout.
    let mut child = crate::process::spawn(
        Command::new("/bin/ps")
            .args(["-axo", "pid=,ppid=,pgid="])
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::null()),
    )?;
    let mut stdout = child.stdout.take().unwrap();
    let result = (|| {
        if unsafe { libc::fcntl(stdout.as_raw_fd(), libc::F_SETFL, libc::O_NONBLOCK) } < 0 {
            return Err(std::io::Error::last_os_error());
        }
        let deadline = Instant::now() + Duration::from_secs(1);
        let mut output = Vec::new();
        loop {
            match stdout.read_to_end(&mut output) {
                Ok(_) => {}
                Err(e)
                    if matches!(
                        e.kind(),
                        std::io::ErrorKind::WouldBlock | std::io::ErrorKind::Interrupted
                    ) => {}
                Err(e) => return Err(e),
            }
            if let Some(status) = child.try_wait()? {
                if !status.success() {
                    return Err(std::io::Error::other("process snapshot failed"));
                }
                stdout.read_to_end(&mut output)?;
                let invalid = || {
                    std::io::Error::new(std::io::ErrorKind::InvalidData, "invalid process snapshot")
                };
                let output = std::str::from_utf8(&output).map_err(|_| invalid())?;
                let mut processes = Vec::new();
                for line in output.lines().filter(|line| !line.trim().is_empty()) {
                    let fields: Vec<_> = line.split_whitespace().collect();
                    if fields.len() != 3 {
                        return Err(invalid());
                    }
                    processes.push((
                        fields[0].parse().map_err(|_| invalid())?,
                        fields[1].parse().map_err(|_| invalid())?,
                        fields[2].parse().map_err(|_| invalid())?,
                    ));
                }
                return Ok(processes);
            }
            if Instant::now() >= deadline {
                return Err(std::io::Error::new(
                    std::io::ErrorKind::TimedOut,
                    "process snapshot timed out",
                ));
            }
            thread::sleep(Duration::from_millis(2));
        }
    })();
    if result.is_err() {
        let _ = child.kill();
        let _ = child.wait();
    }
    result
}

/// terminate_tree stops an isolated command's descendants and owned process groups.
pub(crate) fn terminate_tree(pid: i32) -> std::io::Result<()> {
    let snapshot = process_snapshot();
    let processes = snapshot.as_ref().map(Vec::as_slice).unwrap_or_default();
    let mut tree = vec![(pid, 0, pid)];
    let mut i = 0;
    while i < tree.len() {
        let p = tree[i].0;
        tree.extend(processes.iter().filter(|v| v.1 == p).copied());
        i += 1;
    }
    let own = unsafe { libc::getpgrp() };
    let groups: BTreeSet<_> = tree
        .iter()
        // A descendant can join a sibling job's group. Signal its PID, not that whole group.
        .filter(|(member, _, group)| member == group)
        .map(|v| v.2)
        .filter(|p| *p > 0 && *p != own)
        .collect();
    for sig in [libc::SIGTERM, libc::SIGKILL] {
        for p in &groups {
            unsafe {
                libc::kill(-*p, sig);
            }
        }
        for p in &tree {
            unsafe {
                libc::kill(p.0, sig);
            }
        }
        if sig == libc::SIGTERM {
            thread::sleep(Duration::from_millis(200));
        }
    }
    snapshot.map(|_| ())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn exec_region_observer_preserves_results_and_chain_stopping() {
        let dir = tempfile::tempdir().unwrap();
        let mut workspace = Workspace::open(dir.path().to_str().unwrap()).unwrap();
        let region = std::sync::Arc::new(Mutex::new(crate::terminal::Region::new()));
        let noisy = json!(["/bin/sh", "-c", "dd if=/dev/zero bs=65536 count=5 2>/dev/null; printf '\\377\\303\\251'; printf 'stderr\\n' >&2"]);
        for args in [
            json!({"argv":noisy,"cwd":"."}),
            json!({"argv":noisy,"then":[["/bin/sh","-c","printf second; exit 3"],["/bin/sh","-c","touch forbidden"]],"cwd":"."}),
        ] {
            let mut plain = execute(&mut workspace, &json!({}), &args).unwrap();
            let mut displayed =
                execute_in_region(&mut workspace, &json!({}), &args, Some(&region)).unwrap();
            for value in [&mut plain, &mut displayed] {
                if let Some(steps) = value["data"]["steps"].as_array_mut() {
                    for step in steps {
                        step.as_object_mut().unwrap().remove("duration_ms");
                    }
                } else {
                    value["data"].as_object_mut().unwrap().remove("duration_ms");
                }
            }
            assert_eq!(displayed, plain);
            assert!(!dir.path().join("forbidden").exists());
        }
    }

    #[test]
    fn exec_cancellation_does_not_wait_for_the_display_lock() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().to_owned();
        let region = std::sync::Arc::new(Mutex::new(crate::terminal::Region::new()));
        let display = region.clone();
        let config = json!({"session_id":crate::types::new_id()});
        let execution = config.clone();
        let worker = thread::spawn(move || {
            let mut workspace = Workspace::open(root.to_str().unwrap()).unwrap();
            execute_in_region(
                &mut workspace,
                &execution,
                &json!({"argv":["/bin/sh","-c",
                    "touch ready; while [ ! -f release ]; do sleep 0.01; done; printf first; sleep 0.2; touch emitting; while :; do printf 'next\\n'; sleep 0.01; done"],"cwd":"."}),
                Some(&display),
            ).unwrap()
        });
        let setup = Instant::now() + Duration::from_secs(5);
        while !dir.path().join("ready").exists() && Instant::now() < setup {
            thread::sleep(Duration::from_millis(2));
        }
        if !dir.path().join("ready").exists() {
            crate::cancellation::cancel(&config);
            let result = worker.join().unwrap();
            panic!("command did not reach its readiness marker: {result}");
        }
        let held = region.lock().unwrap();
        fs::write(dir.path().join("release"), "").unwrap();
        let setup = Instant::now() + Duration::from_secs(5);
        while !dir.path().join("emitting").exists() && Instant::now() < setup {
            thread::sleep(Duration::from_millis(2));
        }
        let emitting = dir.path().join("emitting").exists();
        crate::cancellation::cancel(&config);
        let completion = Instant::now() + Duration::from_secs(3);
        while !worker.is_finished() && Instant::now() < completion {
            thread::sleep(Duration::from_millis(2));
        }
        let stopped_while_locked = worker.is_finished();
        drop(held);
        let result = worker.join().unwrap();
        assert!(emitting, "command did not start emitting: {result}");
        assert!(
            stopped_while_locked,
            "capture waited for the display lock: {result}"
        );
        assert_eq!(result["code"], "cancelled");
        assert_eq!(result["effect"], "unknown");
        assert!(result["data"]["stdout_bytes_seen"].as_u64().unwrap() > 0);
    }

    #[test]
    fn exec_argument_failures_use_owned_field_contracts() {
        let d = tempfile::tempdir().unwrap();
        let mut w = Workspace::open(d.path().to_str().unwrap()).unwrap();
        for (args, message) in [
            (
                json!({"argv":[false]}),
                "field \"argv\" must be an array of strings",
            ),
            (
                json!({"argv":["/usr/bin/true"],"then":false}),
                "field \"then\" must be an array of command arrays",
            ),
            (
                json!({"argv":["/usr/bin/true"],"then":[false]}),
                "field \"then\" must be an array of command arrays",
            ),
            (
                json!({"argv":["/usr/bin/true"],"then":[[false]]}),
                "field \"then\" must be an array of command arrays",
            ),
            (
                json!({"argv":["/usr/bin/true"],"cwd":false}),
                "field \"cwd\" must be a string",
            ),
            (
                json!({"argv":["/usr/bin/true"],"timeout_ms":false}),
                "timeout_ms must be an integer",
            ),
            (
                json!({"argv":["/usr/bin/true"],"timeout_ms":null}),
                "timeout_ms must be omitted rather than null",
            ),
            (
                json!({"argv":["/usr/bin/true"],"timeout_ms":0}),
                "timeout_ms must be at least 1",
            ),
            (
                json!({"argv":null}),
                "every command must start with an executable",
            ),
            (
                json!({"argv":["/usr/bin/true"],"unexpected\u{7}":1}),
                "unknown field \"unexpected\\a\"",
            ),
        ] {
            let value = execute(&mut w, &json!({}), &args).unwrap();
            assert_eq!(value["code"], "invalid_arguments", "{args}");
            assert_eq!(value["message"], message, "{args}");
            assert_eq!(value["effect"], "none", "{args}");
        }
        let corrected = execute(
            &mut w,
            &json!({}),
            &json!({"argv":["/usr/bin/true"],"cwd":"."}),
        )
        .unwrap();
        assert_eq!(corrected["ok"], true);
    }

    #[test]
    fn exec_chain_stops_and_reports_effect() {
        let d = tempfile::tempdir().unwrap();
        let mut w = Workspace::open(d.path().to_str().unwrap()).unwrap();
        let v=execute(&mut w,&json!({}),&json!({"argv":["/bin/sh","-c","printf first; exit 3"],"then":[["/bin/sh","-c","touch forbidden"]],"cwd":"."})).unwrap();
        assert_eq!(v["code"], "command_failed");
        assert_eq!(v["data"]["steps"][0]["stdout"], "first");
        assert_eq!(v["data"]["not_run"].as_array().unwrap().len(), 1);
        assert!(!d.path().join("forbidden").exists());
    }
    #[test]
    fn exec_arguments_are_literal() {
        let d = tempfile::tempdir().unwrap();
        let mut w = Workspace::open(d.path().to_str().unwrap()).unwrap();
        let v = execute(
            &mut w,
            &json!({}),
            &json!({"argv":["/bin/echo","$HOME;*"] ,"cwd":"."}),
        )
        .unwrap();
        assert_eq!(v["data"]["stdout"], "$HOME;*\n");
    }

    #[test]
    fn exec_validation_refuses_the_whole_chain_before_any_process_starts() {
        let d = tempfile::tempdir().unwrap();
        fs::write(d.path().join("not-directory"), "file").unwrap();
        let mut w = Workspace::open(d.path().to_str().unwrap()).unwrap();
        let tripwire = json!(["/bin/sh", "-c", "touch tripwire"]);
        for args in [
            json!({"argv":tripwire,"then":[[]],"cwd":"."}),
            json!({"argv":tripwire,"then":[tripwire,["/bin/sh","bad\u{0}argument"]],"cwd":"."}),
            json!({"argv":tripwire,"then":vec![tripwire.clone(); 8],"cwd":"."}),
            json!({"argv":tripwire,"cwd":"missing"}),
            json!({"argv":tripwire,"cwd":"not-directory"}),
            json!({"argv":tripwire,"cwd":"../escape"}),
            json!({"argv":tripwire,"cwd":".git"}),
            json!({"argv":tripwire,"cwd":".","timeout_ms":-1}),
        ] {
            let value = execute(&mut w, &json!({}), &args).unwrap();
            assert_eq!(value["ok"], false, "{args}: {value}");
            assert_eq!(value["effect"], "none", "{args}: {value}");
            assert!(value["data"].is_null(), "{args}: {value}");
            assert!(!d.path().join("tripwire").exists(), "{args}");
        }
    }
}

#[cfg(test)]
fn exec_fixture_python() -> String {
    // Resolve launchers and initialize imports before measuring process-control deadlines.
    let output = Command::new("/usr/bin/python3")
        .args(["-c", "import pathlib, signal, sys; print(sys.executable)"])
        .output()
        .unwrap();
    assert!(output.status.success(), "{output:?}");
    let path = String::from_utf8(output.stdout).unwrap().trim().to_owned();
    assert!(Path::new(&path).is_absolute(), "{path:?}");
    path
}

#[cfg(test)]
fn assert_exec_pids_stopped(dir: &Path, names: &[&str], result: &Value) {
    let mut alive = Vec::new();
    for name in names {
        let marker = dir.join(name);
        let text = fs::read_to_string(&marker).unwrap_or_else(|error| {
            panic!("read {}: {error}; exec outcome: {result}", marker.display())
        });
        let pid: i32 = text.parse().unwrap_or_else(|error| {
            panic!(
                "invalid PID in {}: {error}; exec outcome: {result}",
                marker.display()
            )
        });
        let deadline = Instant::now() + Duration::from_secs(1);
        loop {
            // Independent of the discovery implementation; missing /proc must not skip this assertion.
            let output = Command::new("/bin/ps")
                .args(["-o", "stat=", "-p", &pid.to_string()])
                .output()
                .unwrap();
            assert!(
                output.status.success() || output.status.code() == Some(1),
                "{output:?}"
            );
            let state = String::from_utf8(output.stdout).unwrap();
            let state = state.trim();
            if state.is_empty() || state.starts_with('Z') || state.starts_with('X') {
                break;
            }
            if Instant::now() >= deadline {
                unsafe {
                    libc::kill(pid, libc::SIGKILL);
                }
                alive.push((pid, state.to_owned()));
                break;
            }
            thread::sleep(Duration::from_millis(20));
        }
    }
    assert!(alive.is_empty(), "descendants remain alive: {alive:?}");
}

#[cfg(test)]
mod boundary_tests {
    use super::*;

    #[cfg(target_os = "linux")]
    #[test]
    fn process_discovery_reports_errors_instead_of_verified_cleanup() {
        let dir = tempfile::tempdir().unwrap();
        assert!(process_snapshot_from(&dir.path().join("missing")).is_err());
        fs::create_dir(dir.path().join("123")).unwrap();
        // A vanished PID is expected; malformed or unreadable stat is not.
        assert!(process_snapshot_from(dir.path()).unwrap().is_empty());
        fs::write(dir.path().join("123/stat"), "malformed").unwrap();
        assert!(process_snapshot_from(dir.path()).is_err());
        fs::remove_file(dir.path().join("123/stat")).unwrap();
        fs::create_dir(dir.path().join("123/stat")).unwrap();
        assert!(process_snapshot_from(dir.path()).is_err());
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn process_snapshot_skips_only_vanished_pid_read_errors() {
        let dir = tempfile::tempdir().unwrap();
        fs::create_dir(dir.path().join("123")).unwrap();
        fs::create_dir(dir.path().join("456")).unwrap();
        for (errno, vanished) in [
            (libc::ENOENT, true),
            (libc::ESRCH, true),
            (libc::EACCES, false),
            (libc::EPERM, false),
            (libc::EIO, false),
            (libc::EINTR, false),
            (libc::ENOTDIR, false),
            (libc::EISDIR, false),
        ] {
            let result = process_snapshot_with_reader(dir.path(), &|path| {
                if path == dir.path().join("123/stat") {
                    return Err(std::io::Error::from_raw_os_error(errno));
                }
                assert_eq!(path, dir.path().join("456/stat"));
                Ok("456 (command with ) spaces) S 1 456".into())
            });
            if vanished {
                assert_eq!(result.unwrap(), vec![(456, 1, 456)], "errno {errno}");
            } else {
                assert_eq!(result.unwrap_err().raw_os_error(), Some(errno));
            }
        }
        let error = process_snapshot_with_reader(dir.path(), &|_| {
            Err(std::io::Error::other("stat read failed"))
        })
        .unwrap_err();
        assert_eq!(error.to_string(), "stat read failed");
    }

    #[test]
    fn cancelling_a_descendant_in_a_sibling_group_spares_the_sibling() {
        let dir = tempfile::tempdir().unwrap();
        let workspace = Workspace::open(dir.path().to_str().unwrap()).unwrap();
        let python = exec_fixture_python();
        let mut sibling = Command::new("/bin/sleep")
            .arg("30")
            .process_group(0)
            .spawn()
            .unwrap();
        let script = r#"import os, pathlib, signal, sys, time
if os.fork() == 0:
 os.setpgid(0, int(sys.argv[1]))
 signal.signal(signal.SIGTERM, signal.SIG_IGN)
 pathlib.Path('joined.tmp').write_text(str(os.getpid()))
 os.rename('joined.tmp', 'joined.pid')
time.sleep(30)"#;
        let args = json!({"argv":[python,"-c",script,sibling.id().to_string()],"cwd":"."});
        let command = prepare(&workspace, &args, 120_000).unwrap();
        let cancel = AtomicBool::new(false);
        let result = thread::scope(|s| {
            let job = s.spawn(|| command.execute(&json!({}), &cancel, None, None).unwrap());
            let deadline = Instant::now() + Duration::from_secs(5);
            while !dir.path().join("joined.pid").exists() && Instant::now() < deadline {
                thread::sleep(Duration::from_millis(2));
            }
            cancel.store(true, Ordering::Release);
            job.join().unwrap()
        });
        let sibling_status = sibling.try_wait().unwrap();
        if sibling_status.is_none() {
            sibling.kill().unwrap();
            sibling.wait().unwrap();
        }
        assert_eq!(result["code"], "cancelled", "{result}");
        assert_exec_pids_stopped(dir.path(), &["joined.pid"], &result);
        assert!(
            sibling_status.is_none(),
            "sibling exited: {sibling_status:?}"
        );
    }

    #[test]
    fn exec_timeout_stops_term_resistant_escaped_descendants_with_both_pipe_modes() {
        let python = exec_fixture_python();
        for redirected in [false, true] {
            let dir = tempfile::tempdir().unwrap();
            let script = format!(
                r#"import os,time,pathlib,signal
pathlib.Path('parent.pid').write_text(str(os.getpid()))
if os.fork()==0:
 os.setsid()
 signal.signal(signal.SIGTERM,signal.SIG_IGN)
 if {redirected}:
  fd=os.open(os.devnull,os.O_WRONLY)
  os.dup2(fd,1)
  os.dup2(fd,2)
 pathlib.Path('escaped.pid').write_text(str(os.getpid()))
 if os.fork()==0:
  pathlib.Path('grandchild.pid').write_text(str(os.getpid()))
 time.sleep(30)
time.sleep(30)"#,
                redirected = if redirected { "True" } else { "False" }
            );
            let argv = vec![python.clone(), "-c".into(), script];
            // Exercise both pipe modes without paying the public ten-second timeout floor twice.
            let value = run(
                dir.path(),
                dir.path(),
                ".",
                &argv,
                5000,
                LIMIT,
                &AtomicBool::new(false),
                &json!({}),
                None,
                None,
            )
            .unwrap();
            assert_exec_pids_stopped(
                dir.path(),
                &["parent.pid", "escaped.pid", "grandchild.pid"],
                &value,
            );
            assert_eq!(value["code"], "timeout", "{value}");
            assert_eq!(value["effect"], "unknown");
            assert_eq!(value["data"]["termination_reason"], "timeout");
            assert_eq!(value["data"]["output_may_be_incomplete"], false);
            assert!(value["data"].get("cleanup_error").is_none(), "{value}");
            let mut workspace = Workspace::open(dir.path().to_str().unwrap()).unwrap();
            let next = execute(
                &mut workspace,
                &json!({}),
                &json!({"argv":["/usr/bin/true"],"cwd":"."}),
            )
            .unwrap();
            assert_eq!(next["ok"], true, "{next}");
        }
    }
    #[test]
    fn exec_noisy_output_remains_bounded() {
        let d = tempfile::tempdir().unwrap();
        let mut w = Workspace::open(d.path().to_str().unwrap()).unwrap();
        let value = execute(
            &mut w,
            &json!({}),
            &json!({"argv":["/bin/sh","-c","head -c 100000 /dev/zero | tr '\\000' 'x'"],"cwd":"."}),
        )
        .unwrap();
        assert_eq!(value["ok"], true, "{value}");
        assert_eq!(value["data"]["stdout_bytes_seen"], 100000);
        assert_eq!(value["truncated"], true);
        assert!(crate::types::json_string(&value).len() <= LIMIT);
        assert!(value["data"]["stdout"]
            .as_str()
            .unwrap()
            .contains("bytes omitted"));
    }
    #[test]
    fn exec_timeout_marks_unknown_and_skips_later_steps() {
        let d = tempfile::tempdir().unwrap();
        let mut w = Workspace::open(d.path().to_str().unwrap()).unwrap();
        let value=execute(&mut w,&json!({}),&json!({"argv":["/bin/sh","-c","printf started; sleep 30"],"then":[["/usr/bin/touch","forbidden"]],"cwd":".","timeout_ms":1})).unwrap();
        assert_eq!(value["code"], "timeout", "{value}");
        assert_eq!(value["effect"], "unknown");
        assert_eq!(value["data"]["steps"][0]["timeout_ms"], 10000);
        assert_eq!(value["data"]["steps"][0]["stdout"], "started");
        assert!(!d.path().join("forbidden").exists());
    }
}

#[cfg(test)]
mod cancellation_tests {
    use super::*;

    #[test]
    fn cancellation_before_start_has_no_effect_and_keeps_lookup_precedence() {
        let dir = tempfile::tempdir().unwrap();
        let mut workspace = Workspace::open(dir.path().to_str().unwrap()).unwrap();
        let config = json!({"session_id":"exec-before-start"});
        crate::cancellation::cancel(&config);
        let result = execute(
            &mut workspace,
            &config,
            &json!({"argv":["/bin/sh","-c","touch unexpected"],"cwd":"."}),
        )
        .unwrap();
        assert_eq!(result["code"], "cancelled");
        assert_eq!(result["effect"], "none");
        assert_eq!(
            result["message"],
            "the run was cancelled before the command started"
        );
        assert!(result["data"]["termination_reason"].is_null());
        assert!(!dir.path().join("unexpected").exists());
        let missing = execute(
            &mut workspace,
            &config,
            &json!({"argv":["reagent-nonexistent-test-command"],"cwd":"."}),
        )
        .unwrap();
        assert_eq!(missing["code"], "executable_not_found");
        assert!(
            crate::cancellation::cancelled(&config),
            "execute must never reset cancellation"
        );
    }

    #[test]
    fn real_sigint_and_targeted_cancel_stop_exec_descendants_and_chain() {
        for mode in ["signal", "targeted"] {
            let dir = tempfile::tempdir().unwrap();
            let output = Command::new(std::env::current_exe().unwrap())
                .args([
                    "--exact",
                    "tool_exec::cancellation_tests::exec_cancel_child",
                    "--nocapture",
                ])
                .env("REAGENT_EXEC_CANCEL_TEST", mode)
                .env("REAGENT_EXEC_CANCEL_DIR", dir.path())
                .output()
                .unwrap();
            assert!(
                output.status.success(),
                "{}\n{}",
                utf8(&output.stdout),
                utf8(&output.stderr)
            );
        }
    }

    #[test]
    fn exec_cancel_child() {
        let Ok(mode) = std::env::var("REAGENT_EXEC_CANCEL_TEST") else {
            return;
        };
        let dir = std::env::var("REAGENT_EXEC_CANCEL_DIR").unwrap();
        let python = exec_fixture_python();
        let mut workspace = Workspace::open(&dir).unwrap();
        let mut config = json!({"session_id":"exec-started"});
        if mode == "targeted" {
            config["agent_id"] = json!("t1");
        }
        crate::cancellation::begin(&config);
        let _guard = if mode == "signal" {
            Some(crate::cancellation::install(&config).unwrap())
        } else {
            None
        };
        let waiting = config.clone();
        let ready = Path::new(&dir).join("escaped.pid");
        let signal = mode == "signal";
        let interrupter = thread::spawn(move || {
            let deadline = Instant::now() + Duration::from_secs(5);
            while !ready.exists() && Instant::now() < deadline {
                thread::sleep(Duration::from_millis(2));
            }
            if signal {
                unsafe {
                    libc::kill(libc::getpid(), libc::SIGINT);
                }
            } else {
                crate::cancellation::cancel(&waiting);
            }
            ready.exists()
        });
        let script = "import os,time,pathlib\npathlib.Path('parent.pid').write_text(str(os.getpid()))\npid=os.fork()\nif pid==0:\n os.setsid()\n pathlib.Path('escaped.tmp').write_text(str(os.getpid()))\n os.rename('escaped.tmp','escaped.pid')\nprint('started',flush=True)\ntime.sleep(30)";
        let result = execute(&mut workspace, &config, &json!({"argv":[python,"-c",script],"cwd":".","timeout_ms":1,"then":[["/bin/sh","-c","touch unexpected"]]})).unwrap();
        assert!(
            interrupter.join().unwrap(),
            "exec did not reach its readiness marker; exec outcome: {result}"
        );
        assert_eq!(result["code"], "cancelled", "{result}");
        assert_eq!(result["effect"], "unknown");
        assert_eq!(result["message"], "step 1 of 2: the command was cut short by cancellation; its effects are unknown; the 1 after it did not run");
        assert_eq!(
            result["data"]["steps"][0]["termination_reason"],
            "cancelled"
        );
        assert!(result["data"]["steps"][0]["signal"].is_string());
        assert_eq!(result["data"]["not_run"].as_array().unwrap().len(), 1);
        assert!(!Path::new(&dir).join("unexpected").exists());
        assert!(crate::cancellation::cancelled(&config));
        assert!(!crate::cancellation::cancelled(
            &json!({"session_id":"exec-started","agent_id":"sibling"})
        ));
        let sibling = json!({"session_id":"exec-started","agent_id":"sibling"});
        let unaffected = execute(
            &mut workspace,
            &sibling,
            &json!({"argv":["/usr/bin/true"],"cwd":"."}),
        )
        .unwrap();
        assert_eq!(unaffected["ok"], true);
        let still_cancelled = execute(
            &mut workspace,
            &config,
            &json!({"argv":["/usr/bin/true"],"cwd":"."}),
        )
        .unwrap();
        assert_eq!(still_cancelled["code"], "cancelled");
        assert_eq!(still_cancelled["effect"], "none");
        drop(_guard);
        crate::cancellation::begin(&config);
        let recovered = execute(
            &mut workspace,
            &config,
            &json!({"argv":["/usr/bin/true"],"cwd":"."}),
        )
        .unwrap();
        assert_eq!(recovered["ok"], true);
        assert_exec_pids_stopped(Path::new(&dir), &["parent.pid", "escaped.pid"], &result);
    }
}

#[cfg(test)]
mod overlap_tests {
    use super::*;

    #[test]
    fn foreground_steps_see_a_live_job_even_in_a_single_agent_session() {
        let dir = tempfile::tempdir().unwrap();
        let mut workspace = Workspace::open(dir.path().to_str().unwrap()).unwrap();
        let config = json!({"session_id":crate::types::new_id()});
        let args = json!({"argv":["/bin/sh","-c","echo ready; exec sleep 30"],"cwd":"."});
        let job = prepare(&workspace, &args, 120_000).unwrap();
        let tail = Mutex::new(ExecTail::default());
        let cancel = AtomicBool::new(false);
        thread::scope(|scope| {
            let handle = scope.spawn(|| job.execute(&config, &cancel, None, Some(&tail)).unwrap());
            let deadline = Instant::now() + Duration::from_secs(5);
            while tail.lock().unwrap().lines().is_empty() && Instant::now() < deadline {
                thread::sleep(Duration::from_millis(2));
            }
            let running_lines = tail.lock().unwrap().lines();
            let foreground = json!({"argv":["/usr/bin/true"],"then":[["/usr/bin/true"]],"cwd":"."});
            let result = execute(&mut workspace, &config, &foreground).unwrap();
            cancel.store(true, Ordering::Release);
            let stopped = handle.join().unwrap();
            assert_eq!(running_lines, ["ready"]);
            assert_eq!(stopped["code"], "cancelled");
            assert_eq!(stopped["effect"], "unknown");
            assert_eq!(result["ok"], true);
            for step in result["data"]["steps"].as_array().unwrap() {
                assert_eq!(
                    step["concurrent_exec"],
                    json!([{"agent_id":"root","argv":args["argv"],"cwd":"."}])
                );
            }
        });
        let after = execute(
            &mut workspace,
            &config,
            &json!({"argv":["/usr/bin/true"],"cwd":"."}),
        )
        .unwrap();
        assert!(after["data"].get("concurrent_exec").is_none());
    }

    #[test]
    fn small_step_budgets_bound_many_overlaps_including_long_agent_ids() {
        let dir = tempfile::tempdir().unwrap();
        let config = json!({"session_id":crate::types::new_id(),"agent_id":"é<&".repeat(1000)});
        let argv = ["command".repeat(100)];
        let mut workspace = Workspace::open(dir.path().to_str().unwrap()).unwrap();
        let _claims: Vec<_> = (0..64)
            .map(|_| start_exec(&config, &workspace.root, &argv, ".", 1).0)
            .collect();
        let cmd = json!(["/usr/bin/true"]);
        let args = json!({"argv":cmd,"then":vec![cmd.clone();7],"cwd":"."});
        let result = execute(&mut workspace, &config, &args).unwrap();
        assert_eq!(result["ok"], true);
        for step in result["data"]["steps"].as_array().unwrap() {
            let notices = &step["concurrent_exec"];
            assert_eq!(
                notices.as_array().unwrap().last().unwrap()["truncated"],
                true
            );
            assert!(crate::types::json_string(notices).len() <= (LIMIT - 1024) / 16);
        }
    }

    #[test]
    fn overlap_is_advisory_tree_scoped_canonical_and_per_chain_step() {
        for mode in [
            "same",
            "descendant",
            "ancestor",
            "alias",
            "disjoint",
            "other-tree",
            "bounds",
            "chain",
        ] {
            let dir = tempfile::tempdir().unwrap();
            let shared = dir.path().join("shared");
            fs::create_dir(&shared).unwrap();
            fs::create_dir(shared.join("nested")).unwrap();
            fs::create_dir(dir.path().join("shared-other")).unwrap();
            std::os::unix::fs::symlink(&shared, dir.path().join("alias")).unwrap();
            let root = match mode {
                "descendant" => shared.join("nested"),
                "ancestor" => dir.path().to_owned(),
                "alias" => dir.path().join("alias"),
                "disjoint" => dir.path().join("shared-other"),
                _ => shared.clone(),
            };
            let tree = crate::types::new_id();
            let child_config = json!({"agents":true,"agent_tree_id":tree,"session_id":format!("{tree}-child"),"agent_id":"t1"});
            let root_config = json!({"agents":true,"session_id":if mode == "other-tree" {format!("{tree}-other")} else {tree.clone()}});
            let script = "touch ready; while [ ! -e release ]; do sleep 0.01; done";
            let mut argv = vec!["/bin/sh".to_owned(), "-c".to_owned(), script.to_owned()];
            if mode == "bounds" {
                argv.extend((0..10).map(|_| "é<&".repeat(1000)));
            }
            let args = json!({"argv":argv,"cwd":"."});
            let child_root = shared.clone();
            let child = thread::spawn(move || {
                let mut workspace = Workspace::open(child_root.to_str().unwrap()).unwrap();
                execute(&mut workspace, &child_config, &args).unwrap()
            });
            let deadline = Instant::now() + Duration::from_secs(5);
            while !shared.join("ready").exists() && Instant::now() < deadline {
                thread::sleep(Duration::from_millis(2));
            }
            let ready = shared.join("ready").exists();
            let mut workspace = Workspace::open(root.to_str().unwrap()).unwrap();
            let mut args = json!({"argv":["/usr/bin/true"],"cwd":"."});
            if mode == "chain" {
                args["then"] = json!([["/usr/bin/true"]]);
            }
            let observed = execute(&mut workspace, &root_config, &args).unwrap();
            fs::write(shared.join("release"), "done").unwrap();
            let finished = child.join().unwrap();
            assert!(ready, "child was not ready: {mode}");
            assert_eq!(finished["ok"], true);
            assert_eq!(observed["ok"], true, "{mode}: {observed}");
            let steps = if mode == "chain" {
                observed["data"]["steps"].as_array().unwrap().clone()
            } else {
                vec![observed["data"].clone()]
            };
            for step in steps {
                if mode == "disjoint" || mode == "other-tree" {
                    assert!(step.get("concurrent_exec").is_none(), "{mode}: {step}");
                    continue;
                }
                let notices = step["concurrent_exec"].as_array().unwrap();
                assert_eq!(notices.len(), 1);
                let notice = &notices[0];
                assert_eq!(notice["agent_id"], "t1");
                assert_eq!(notice["cwd"], ".");
                assert_eq!(notice["argv"][0], "/bin/sh");
                if mode == "bounds" {
                    assert_eq!(notice["truncated"], true);
                    assert!(notice["argv"].as_array().unwrap().len() <= 8);
                    assert!(crate::types::json_string(notice).len() <= 1024);
                } else {
                    assert!(notice.get("truncated").is_none());
                }
            }
            let after = execute(
                &mut workspace,
                &root_config,
                &json!({"argv":["/usr/bin/true"],"cwd":"."}),
            )
            .unwrap();
            assert!(
                after["data"].get("concurrent_exec").is_none(),
                "completed registration remained active"
            );
            let failed = execute(
                &mut workspace,
                &root_config,
                &json!({"argv":["/reagent/not-present"],"cwd":"."}),
            )
            .unwrap();
            assert_eq!(failed["code"], "process_start_failed");
            let mut sibling_config = root_config.clone();
            sibling_config["agent_id"] = json!("t2");
            let sibling = execute(
                &mut workspace,
                &sibling_config,
                &json!({"argv":["/usr/bin/true"],"cwd":"."}),
            )
            .unwrap();
            assert!(
                sibling["data"].get("concurrent_exec").is_none(),
                "failed registration remained active"
            );
        }
    }
}

#[cfg(test)]
mod environment_tests {
    use super::*;

    const ALLOWED: [&str; 9] = [
        "PATH",
        "HOME",
        "TMPDIR",
        "LANG",
        "LC_ALL",
        "GOROOT",
        "GOPATH",
        "GOCACHE",
        "GOMODCACHE",
    ];

    // The child test owns its whole environment, so no other test sees the secrets it sets.
    #[test]
    fn exec_child_sees_only_allowlisted_environment_in_requested_cwd() {
        let output = Command::new(std::env::current_exe().unwrap())
            .args([
                "--exact",
                "tool_exec::environment_tests::environment_child",
                "--nocapture",
            ])
            .env_clear()
            .env("REAGENT_EXEC_ENV_TEST", "1")
            .env("PATH", "/usr/bin:/bin")
            .env("HOME", "/reagent-home")
            .env("LANG", "C")
            .env("GOPATH", "/reagent-gopath")
            .env("OPENAI_API_KEY", "must-not-pass")
            .env("ANTHROPIC_API_KEY", "must-not-pass")
            .env("ANTHROPIC_AUTH_TOKEN", "must-not-pass")
            .env("REAGENT_ANTHROPIC_API_KEY_COMMAND", "printf must-not-pass")
            .env("REAGENT_HIDDEN", "must-not-pass")
            .output()
            .unwrap();
        assert!(
            output.status.success(),
            "{}\n{}",
            String::from_utf8_lossy(&output.stdout),
            String::from_utf8_lossy(&output.stderr)
        );
        assert!(String::from_utf8_lossy(&output.stdout).contains("1 passed"));
    }

    #[test]
    fn environment_child() {
        if std::env::var_os("REAGENT_EXEC_ENV_TEST").is_none() {
            return;
        }
        let dir = tempfile::tempdir().unwrap();
        fs::create_dir(dir.path().join("sub")).unwrap();
        let mut workspace = Workspace::open(dir.path().to_str().unwrap()).unwrap();
        let out = execute(
            &mut workspace,
            &json!({}),
            &json!({"argv":["env"],"then":[["pwd"]],"cwd":"sub"}),
        )
        .unwrap();
        assert_eq!(out["ok"], true, "{out}");
        let steps = &out["data"]["steps"];
        assert_eq!(steps[0]["resolved_executable"], "/usr/bin/env");
        let mut seen: Vec<String> = steps[0]["stdout"]
            .as_str()
            .unwrap()
            .lines()
            .map(String::from)
            .collect();
        seen.sort();
        let mut expected: Vec<String> = std::env::vars()
            .filter(|(key, _)| ALLOWED.contains(&key.as_str()))
            .map(|(key, value)| format!("{key}={value}"))
            .collect();
        expected.sort();
        assert_eq!(seen, expected);
        assert_eq!(
            steps[1]["stdout"],
            format!("{}\n", workspace.root.join("sub").display())
        );
    }
}

#[cfg(test)]
mod path_tests {
    use super::*;
    use std::os::unix::fs::PermissionsExt;

    #[test]
    fn relative_path_lookup_obeys_errdot_without_changing_explicit_paths() {
        for (mode, debug) in [
            ("dot", None),
            ("dot-disabled", Some("execerrdot=0")),
            ("dot-duplicates-enabled", Some("execerrdot=0,execerrdot=1")),
            ("dot-duplicates-disabled", Some("execerrdot=1,execerrdot=0")),
            ("dot-other", Some("execerrdot=00")),
            ("dot-empty", Some("execerrdot=0,execerrdot=")),
            ("relative", None),
            ("relative-disabled", Some("execerrdot=0")),
            ("empty-element", None),
            ("empty-path", None),
            ("unset-path", None),
            ("absolute", None),
            ("explicit", None),
            ("cancelled-dot", None),
            ("cancelled-missing", None),
        ] {
            let mut command = Command::new(std::env::current_exe().unwrap());
            command
                .args([
                    "--exact",
                    "tool_exec::path_tests::path_child",
                    "--nocapture",
                ])
                .env("REAGENT_EXEC_PATH_TEST", mode)
                .env_remove("GODEBUG");
            if let Some(debug) = debug {
                command.env("GODEBUG", debug);
            }
            let output = command.output().unwrap();
            assert!(
                output.status.success(),
                "{mode}: {}\n{}",
                String::from_utf8_lossy(&output.stdout),
                String::from_utf8_lossy(&output.stderr)
            );
        }
    }

    #[test]
    fn path_child() {
        let Ok(mode) = std::env::var("REAGENT_EXEC_PATH_TEST") else {
            return;
        };
        let dir = tempfile::tempdir().unwrap();
        fs::create_dir(dir.path().join("bin")).unwrap();
        for relative in ["local-command", "bin/local-command"] {
            let file = dir.path().join(relative);
            fs::write(&file, "#!/bin/sh\nprintf 'ran\\n'\n: > executed\n").unwrap();
            fs::set_permissions(file, fs::Permissions::from_mode(0o755)).unwrap();
        }
        std::env::set_current_dir(dir.path()).unwrap();
        match mode.as_str() {
            "relative" | "relative-disabled" => std::env::set_var("PATH", "./bin"),
            "empty-element" => std::env::set_var("PATH", ":/reagent-missing-path"),
            "empty-path" => std::env::set_var("PATH", ""),
            "unset-path" => std::env::remove_var("PATH"),
            "absolute" => std::env::set_var("PATH", dir.path()),
            _ => std::env::set_var("PATH", "."),
        }
        let config = json!({"session_id":crate::types::new_id()});
        if mode.starts_with("cancelled-") {
            crate::cancellation::cancel(&config);
        }
        let command = match mode.as_str() {
            "explicit" => "./local-command",
            "cancelled-missing" => "missing-command",
            _ => "local-command",
        };
        let mut workspace = Workspace::open(dir.path().to_str().unwrap()).unwrap();
        let out = execute(
            &mut workspace,
            &config,
            &json!({"argv":[command],"cwd":"."}),
        )
        .unwrap();
        let success = matches!(
            mode.as_str(),
            "dot-disabled"
                | "dot-duplicates-disabled"
                | "relative-disabled"
                | "absolute"
                | "explicit"
        );
        let (code, message) = if success {
            ("ok", String::new())
        } else if matches!(
            mode.as_str(),
            "empty-path" | "unset-path" | "cancelled-missing"
        ) {
            (
                "executable_not_found",
                format!("no such executable on PATH: {command}"),
            )
        } else if mode == "cancelled-dot" {
            (
                "cancelled",
                "the run was cancelled before the command started".into(),
            )
        } else {
            ("process_start_failed", "operation failed".into())
        };
        assert_eq!(out["ok"], success, "{out}");
        assert_eq!(out["code"], code, "{out}");
        assert_eq!(out["message"], message, "{out}");
        assert_eq!(out["effect"], if success { "applied" } else { "none" });
        assert_eq!(out["data"]["stdout"], if success { "ran\n" } else { "" });
        assert_eq!(dir.path().join("executed").exists(), success);
        let resolved = match mode.as_str() {
            "relative" | "relative-disabled" => "bin/local-command".into(),
            "absolute" => dir
                .path()
                .join("local-command")
                .to_string_lossy()
                .into_owned(),
            "explicit" => "./local-command".into(),
            _ => command.to_owned(),
        };
        assert_eq!(out["data"]["resolved_executable"], resolved);
        if !success {
            assert_eq!(out["data"]["exit_code"], Value::Null);
            assert_eq!(out["data"]["stdout_bytes_seen"], 0);
        }
    }
}
