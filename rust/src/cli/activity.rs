use super::palette::{ACCENT, ERROR, EXEC, MUTED, SUCCESS, WARNING};
use super::{
    columns, display, number, plural, sanitize, styled, text, truncate, width, yes, DIM, RESET,
};
use serde_json::{json, Value};

/// Begin turn resets presentation-only state without changing session history.
pub fn begin_turn(state: &mut Value) {
    let agents = state["_display"]["agents"]
        .as_object()
        .cloned()
        .unwrap_or_default();
    state["_display"] = json!({"printed":false,"reads":[],"searches":0,"listings":0,"housekeeping":0,"recap":[],"agents":agents,"agents_ran":false});
}

/// Tool finished displays one outcome immediately and accumulates browsing and effects.
pub fn tool_finished(call: &Value, outcome: &Value, config: &Value, state: &mut Value) {
    tool_finished_in_region(call, outcome, config, state, None);
}

/// Tool finished in region inserts an outcome above retained terminal input.
pub fn tool_finished_in_region(
    call: &Value,
    outcome: &Value,
    config: &Value,
    state: &mut Value,
    region: Option<&crate::terminal::RegionHandle>,
) {
    if !yes(config, "_display") {
        return;
    }
    super::model_finished(region);
    if text(call, "name") == "switch_workspace"
        && yes(outcome, "ok")
        && yes(&outcome["data"], "changed")
        && !yes(config, "read_only")
        && !yes(state, "plan")
    {
        let workspace = sanitize(&super::short_path(text(&outcome["data"], "workspace")));
        let warning = format!("! exec mode: commands run as you, in {workspace}, and can read, write, and use the network");
        let warning = if styled(2) {
            format!("{DIM}{warning}{RESET}\n")
        } else {
            format!("{warning}\n")
        };
        crate::terminal::output(region, 2, &warning);
    }
    crate::terminal::output(
        region,
        2,
        &activity_text(call, outcome, state, styled(2), columns(2)),
    );
}

/// Progress text writes intermediate model commentary to stderr, not the final reply.
pub fn progress_text(message: &str, config: &Value, state: &mut Value) {
    progress_text_in_region(message, config, state, None);
}

/// Progress text in region leaves model commentary above the retained caret.
pub fn progress_text_in_region(
    message: &str,
    config: &Value,
    state: &mut Value,
    region: Option<&crate::terminal::RegionHandle>,
) {
    if message.is_empty() || !yes(config, "_display") {
        return;
    }
    if styled(2) && yes(&state["_display"], "printed") {
        crate::terminal::output(region, 2, "\n");
    }
    crate::terminal::output(
        region,
        2,
        &format!("{}\n", display(message, styled(2), columns(2).min(100))),
    );
    state["_display"]["printed"] = json!(true);
}

fn args(call: &Value) -> Option<Value> {
    let a: Value = serde_json::from_str(text(call, "arguments")).ok()?;
    if !a.is_object() && !a.is_null() {
        return None;
    }
    let fields: &[&str] = match text(call, "name") {
        "read_file"
        | "view_image"
        | "list_files"
        | "write_file"
        | "delete_file"
        | "switch_workspace"
        | "request_workspace_access" => &["path"],
        "generate_image" => &["output_path"],
        "edit_file" => &["path", "expected_sha256", "old_text", "new_text"],
        "search_text" => &["path", "query"],
        "report_friction" => &["category", "summary"],
        "exec" => &["cwd"],
        "echo" => &["text"],
        _ => &[],
    };
    if fields
        .iter()
        .any(|f| !a[*f].is_null() && !a[*f].is_string())
    {
        return None;
    }
    if text(call, "name") == "exec" {
        let strings = |v: &Value| {
            v.is_null()
                || v.as_array()
                    .is_some_and(|a| a.iter().all(|v| v.is_string() || v.is_null()))
        };
        if !strings(&a["argv"])
            || (!a["then"].is_null()
                && !a["then"].as_array().is_some_and(|a| a.iter().all(strings)))
        {
            return None;
        }
    }
    Some(a)
}

fn go_value(v: &Value) -> String {
    match v {
        Value::Null => "<nil>".into(),
        Value::String(s) => s.clone(),
        Value::Number(number) => {
            let value = number.as_f64().unwrap();
            let absolute = value.abs();
            if absolute != 0.0 && !(1e-4..1e6).contains(&absolute) {
                let scientific = format!("{value:e}");
                let (mantissa, exponent) = scientific.split_once('e').unwrap();
                return format!("{mantissa}e{:+03}", exponent.parse::<i32>().unwrap());
            }
            value.to_string()
        }
        Value::Array(a) => format!("[{}]", a.iter().map(go_value).collect::<Vec<_>>().join(" ")),
        Value::Object(o) => {
            let mut keys: Vec<_> = o.keys().collect();
            keys.sort();
            format!(
                "map[{}]",
                keys.iter()
                    .map(|k| format!("{k}:{}", go_value(&o[*k])))
                    .collect::<Vec<_>>()
                    .join(" ")
            )
        }
        _ => v.to_string(),
    }
}

fn argument_summary(raw: &str) -> String {
    let parsed = serde_json::from_str::<Value>(raw).ok();
    if let Some(o) = parsed.as_ref().and_then(Value::as_object) {
        let mut keys: Vec<_> = o.keys().collect();
        keys.sort();
        return keys
            .into_iter()
            .filter(|k| {
                !matches!(
                    k.as_str(),
                    "content" | "old_text" | "new_text" | "edits" | "append_text"
                )
            })
            .filter_map(|k| {
                let value = go_value(&o[k]);
                (value.len() <= 60).then(|| format!("{k}={value}"))
            })
            .collect::<Vec<_>>()
            .join(" ");
    }
    if parsed.is_some_and(|v| v.is_null()) {
        return String::new();
    }
    let mut end = raw.len().min(60);
    while !raw.is_char_boundary(end) {
        end -= 1;
    }
    raw[..end].into()
}

fn one_row(s: &str) -> String {
    sanitize(s).replace('\n', "↵")
}

fn command(a: &Value) -> String {
    let mut result = a["argv"]
        .as_array()
        .into_iter()
        .flatten()
        .map(|v| {
            let original = v.as_str().unwrap_or("");
            let safe = one_row(original);
            if original.contains('\n')
                || safe.is_empty()
                || safe.chars().any(|c| " $`\\\"'*?[]{}()<>|&;".contains(c))
            {
                format!("'{}'", safe.replace('\'', "'\\''"))
            } else {
                safe
            }
        })
        .collect::<Vec<_>>()
        .join(" ");
    for argv in a["then"].as_array().into_iter().flatten() {
        result.push_str(&format!(" && {}", command(&json!({"argv":argv}))));
    }
    if !text(a, "cwd").is_empty() && text(a, "cwd") != "." {
        result.push_str(&format!(" in {}", one_row(text(a, "cwd"))));
    }
    result
}

/// Progress label describes browsing and execution only while the tool runs.
pub(super) fn progress_label(call: &Value) -> Option<String> {
    let verb = match text(call, "name") {
        "read_file" => "reading",
        "view_image" => "viewing",
        "generate_image" => "generating image",
        "list_files" => "listing",
        "search_text" => "searching",
        "exec" => "running",
        _ => return None,
    };
    let a = args(call);
    let mut target = target(call, a.as_ref());
    if text(call, "name") == "search_text" {
        if let Some(a) = &a {
            if let Some(paths) = a["paths"].as_array() {
                let paths = paths
                    .iter()
                    .filter_map(Value::as_str)
                    .map(one_row)
                    .collect::<Vec<_>>()
                    .join(", ");
                target = format!("\"{}\" in {paths}", one_row(text(a, "query")));
            }
        }
    }
    Some(format!("{verb} {}", one_row(&target)))
}

fn target(call: &Value, a: Option<&Value>) -> String {
    if let Some(a) = a {
        match text(call, "name") {
            "read_file"
            | "view_image"
            | "list_files"
            | "edit_file"
            | "write_file"
            | "delete_file"
            | "switch_workspace"
            | "request_workspace_access" => return sanitize(text(a, "path")),
            "generate_image" => return sanitize(text(a, "output_path")),
            "search_text" => {
                let delimiter = if yes(a, "regex") { "/" } else { "\"" };
                return format!(
                    "{delimiter}{}{delimiter} in {}",
                    one_row(text(a, "query")),
                    sanitize(text(a, "path"))
                );
            }
            "exec" => return command(a),
            "report_friction" => {
                return sanitize(&format!("{}: {}", text(a, "category"), text(a, "summary")))
            }
            "echo" => return format!("\"{}\"", sanitize(text(a, "text"))),
            _ => {}
        }
    }
    truncate(&sanitize(&argument_summary(text(call, "arguments"))), 160)
}

fn remember_agents(name: &str, outcome: &Value, state: &mut Value) {
    if !yes(outcome, "ok") {
        return;
    }
    let data = &outcome["data"];
    let records = match name {
        "spawn" | "send" => std::slice::from_ref(data),
        "wait" => data["statuses"]
            .as_array()
            .map(Vec::as_slice)
            .unwrap_or(&[]),
        "threads" => data
            .as_array()
            .or_else(|| data["threads"].as_array())
            .map(Vec::as_slice)
            .unwrap_or(&[]),
        _ => return,
    };
    for record in records {
        let id = text(record, "id");
        let name = text(record, "name");
        if !id.is_empty() && !name.is_empty() {
            state["_display"]["agents"][id] = json!(name);
        }
    }
}

/// Agent label resolves a display name without changing the stored roster.
pub(super) fn agent_label(id: &str, state: &Value) -> String {
    let name = state["_display"]["agents"][id].as_str().or_else(|| {
        ["agent_roster", "agent_receipts"].iter().find_map(|key| {
            state[*key]
                .as_array()?
                .iter()
                .find(|record| text(record, "id") == id)
                .map(|record| text(record, "name"))
                .filter(|name| !name.is_empty())
        })
    });
    one_row(name.unwrap_or(id))
}

fn agent_target(name: &str, a: Option<&Value>, outcome: &Value, state: &Value) -> Option<String> {
    if !matches!(
        name,
        "spawn" | "send" | "wait" | "cancel" | "dismiss" | "reset"
    ) {
        return None;
    }
    let Some(a) = a.filter(|a| a.is_object()) else {
        return Some("invalid arguments".into());
    };
    if name == "wait" {
        return Some(match a["ids"].as_array() {
            Some(ids) if ids.iter().all(Value::is_string) => ids
                .iter()
                .map(|id| agent_label(id.as_str().unwrap(), state))
                .collect::<Vec<_>>()
                .join(", "),
            _ => "invalid arguments".into(),
        });
    }
    let data = &outcome["data"];
    let label = [text(a, "name"), text(data, "name")]
        .into_iter()
        .find(|s| !s.is_empty())
        .map(one_row)
        .or_else(|| {
            [text(a, "id"), text(data, "id")]
                .into_iter()
                .find(|s| !s.is_empty())
                .map(|id| agent_label(id, state))
        })
        .unwrap_or_else(|| "agent".into());
    if name == "spawn" || name == "send" {
        let key = if name == "spawn" { "task" } else { "message" };
        let summary = serde_json::to_string(&one_row(text(a, key))).unwrap();
        let target = format!("{label}: {summary}");
        if name == "spawn" {
            let authority = [text(data, "authority"), text(a, "authority")]
                .into_iter()
                .find(|s| !s.is_empty())
                .unwrap_or("read");
            return Some(format!("({}) {target}", one_row(authority)));
        }
        return Some(target);
    }
    Some(label)
}

fn elapsed(ms: i64) -> String {
    if ms < 60_000 {
        format!("{:.1}s", ms as f64 / 1000.)
    } else {
        format!("{}m{:02}s", ms / 60_000, ms / 1000 % 60)
    }
}

fn edit_summary(data: &Value) -> String {
    let mut parts = Vec::new();
    if number(data, "edits") > 0 {
        parts.push(plural(number(data, "edits"), "edit", "edits"));
    }
    if number(data, "appended_bytes") > 0 {
        parts.push("append".into());
    }
    parts.join(" + ")
}

fn recap(call: &Value, outcome: &Value, target: &str, a: Option<&Value>) -> String {
    if text(outcome, "effect") == "none" {
        return String::new();
    }
    let data = &outcome["data"];
    match text(call, "name") {
        "edit_file" => {
            let summary = edit_summary(data);
            if !summary.is_empty()
                && a.is_some_and(|a| a.get("edits").is_some() || a.get("append_text").is_some())
            {
                return format!("changed {target} ({summary})");
            }
            format!("changed {target}")
        }
        "write_file" => format!(
            "{} {target}",
            if text(data, "operation") == "create" {
                "created"
            } else {
                "replaced"
            }
        ),
        "delete_file" if yes(data, "recursive") => {
            let mut s = format!(
                "deleted {} paths under {target}",
                number(data, "removed_count")
            );
            if !yes(outcome, "ok") {
                s.push_str(&format!(
                    " (partial; stopped at {})",
                    sanitize(text(data, "failed_path"))
                ));
            }
            s
        }
        "delete_file" => format!("deleted {target}"),
        "exec" if a.is_some_and(|a| yes(a, "background")) => format!("started {target}"),
        "exec" => format!("ran {target}"),
        _ => String::new(),
    }
}

fn activity_text(
    call: &Value,
    outcome: &Value,
    state: &mut Value,
    styled: bool,
    columns: usize,
) -> String {
    if !state["_display"].is_object() {
        begin_turn(state);
    }
    let name = text(call, "name");
    let a = args(call);
    remember_agents(name, outcome, state);
    if yes(outcome, "ok") {
        if matches!(name, "spawn" | "send" | "wait") {
            state["_display"]["agents_ran"] = json!(true);
        }
        match name {
            "wait" | "dismiss" | "threads" | "reset" if !yes(&outcome["data"], "timed_out") => {
                state["_display"]["housekeeping"] =
                    json!(number(&state["_display"], "housekeeping") + 1);
                return String::new();
            }
            "read_file" if a.is_some() => {
                let data = &outcome["data"];
                let reads = state["_display"]["reads"].as_array_mut().unwrap();
                let mut remember = |path: &str| {
                    if !path.is_empty() {
                        let key = json!([outcome["workspace"], path]);
                        if !reads.contains(&key) {
                            reads.push(key);
                        }
                    }
                };
                if let Some(files) = data["files"].as_array() {
                    for file in files {
                        remember(text(file, "path"));
                    }
                    let failed = data["errors"].as_array().map_or(0, Vec::len);
                    let omitted = data["omitted"].as_array().map_or(0, Vec::len);
                    if failed > 0 || omitted > 0 {
                        let mut parts = Vec::new();
                        if failed > 0 {
                            parts.push(format!("{failed} failed"));
                        }
                        if omitted > 0 {
                            parts.push(format!("{omitted} omitted"));
                        }
                        return format!("  ! read_file → {}\n", parts.join("; "));
                    }
                } else {
                    remember(text(a.as_ref().unwrap(), "path"));
                }
                return String::new();
            }
            "list_files" | "search_text" => {
                let key = if name == "list_files" {
                    "listings"
                } else {
                    "searches"
                };
                state["_display"][key] = json!(number(&state["_display"], key) + 1);
                return String::new();
            }
            _ => {}
        }
    }
    let original_target =
        agent_target(name, a.as_ref(), outcome, state).unwrap_or_else(|| target(call, a.as_ref()));
    let mut target = original_target.clone();
    let (mut mark, mut color) = if yes(outcome, "ok") {
        ("✓", SUCCESS)
    } else {
        ("✗", ERROR)
    };
    let code = text(outcome, "code");
    let mut result = String::new();
    if code == "not_executed" {
        mark = "–";
        color = DIM;
        result = format!("not run: {}", sanitize(text(outcome, "message")));
    } else {
        if !yes(outcome, "ok") {
            result = truncate(
                &sanitize(&format!("{code}: {}", text(outcome, "message"))),
                120,
            );
        }
        if yes(outcome, "ok") || name == "exec" {
            let data = &outcome["data"];
            match name {
                "view_image" | "generate_image" => {
                    result = format!("{} × {}", number(data, "width"), number(data, "height"));
                    if yes(data, "preview_resized") {
                        result.push_str("; preview resized");
                    }
                }
                "write_file" => match text(data, "operation") {
                    "create" => {
                        let n = number(data, "size_bytes");
                        let size = if n < 1000 {
                            format!("{n} B")
                        } else if n < 1_000_000 {
                            format!("{:.1} KB", n as f64 / 1000.)
                        } else {
                            format!("{:.1} MB", n as f64 / 1e6)
                        };
                        target.push_str(&format!(" (created, {size})"));
                    }
                    "overwrite" => target.push_str(" (replaced)"),
                    _ => {}
                },
                "edit_file" => {
                    result = if yes(data, "changed") {
                        edit_summary(data)
                    } else {
                        "no change".into()
                    };
                }
                "exec"
                    if a.as_ref().is_some_and(|a| yes(a, "background")) && yes(outcome, "ok") =>
                {
                    result = format!("background job {}", sanitize(text(data, "id")));
                }
                "exec" if a.is_some() && (data.is_object() || data.is_null()) => {
                    let steps = data["steps"].as_array();
                    let chained = a.as_ref().unwrap()["then"]
                        .as_array()
                        .is_some_and(|a| !a.is_empty())
                        && steps.is_some_and(|s| !s.is_empty());
                    let last = if chained {
                        steps.unwrap().last().unwrap()
                    } else {
                        data
                    };
                    let ms = if chained {
                        steps
                            .unwrap()
                            .iter()
                            .map(|s| number(s, "duration_ms"))
                            .sum()
                    } else {
                        number(data, "duration_ms")
                    };
                    match code {
                        "timeout" => {
                            mark = "!";
                            color = WARNING;
                            result = format!("timed out after {}; effects unknown", elapsed(ms));
                        }
                        "cancelled" => {
                            mark = "!";
                            color = WARNING;
                            result = "cancelled; effects unknown".into();
                        }
                        _ => {
                            if let Some(signal) = last["signal"].as_str() {
                                mark = "✗";
                                color = ERROR;
                                result = format!("signal: {} in {}", sanitize(signal), elapsed(ms));
                            } else if let Some(exit) = last["exit_code"].as_i64() {
                                result = format!("exit {exit} in {}", elapsed(ms));
                            }
                            let skipped = data["not_run"].as_array().map_or(0, Vec::len);
                            if chained && skipped > 0 {
                                result.push_str(&format!(
                                    " at step {} of {}",
                                    steps.unwrap().len(),
                                    steps.unwrap().len() + skipped
                                ));
                            }
                        }
                    }
                }
                "switch_workspace" => {
                    target = sanitize(text(data, "workspace"));
                    result = if yes(data, "changed") {
                        "selected"
                    } else {
                        "already active"
                    }
                    .into();
                }
                "request_workspace_access" => result = "approved for this conversation".into(),
                "wait" if yes(data, "timed_out") => {
                    result = "timed out; agents still running".into()
                }
                "echo" if a.is_some() => {
                    target = serde_json::to_string(&sanitize(text(a.as_ref().unwrap(), "text")))
                        .unwrap()
                        .replace('\u{2028}', "\\u2028")
                        .replace('\u{2029}', "\\u2029")
                }
                _ => {}
            }
        }
    }
    if name == "generate_image" && text(outcome, "effect") == "unknown" {
        mark = "!";
        color = WARNING;
        result = if text(&outcome["data"], "remote_generation") == "completed" {
            "artifact publication uncertain; inspect before continuing"
        } else {
            "remote effects unknown; do not retry automatically"
        }
        .into();
    }
    let effect = recap(call, outcome, &original_target, a.as_ref());
    if !effect.is_empty() {
        state["_display"]["recap"]
            .as_array_mut()
            .unwrap()
            .push(json!(effect));
    }
    let prefix = format!("  {mark} {} ", sanitize(name));
    if columns == 0 {
        target = truncate(&target, 160);
    } else {
        let available =
            columns.saturating_sub(width(&prefix) + if result.is_empty() { 0 } else { 3 });
        if available < 1 {
            target.clear();
            result.clear();
        } else if width(&target) + width(&result) > available {
            let budget = (available - width(&result).min(available / 3)).max(1);
            target = truncate(&target, budget);
            let remaining = available.saturating_sub(width(&target));
            if remaining == 0 {
                result.clear();
            } else {
                result = truncate(&result, remaining);
            }
        }
    }
    let mut out = if styled {
        let kind = match name {
            "read_file" | "view_image" | "list_files" | "search_text" | "git_inspect"
            | "recall" => MUTED,
            "write_file" | "edit_file" | "delete_file" | "generate_image" => ACCENT,
            "exec" => EXEC,
            _ => "",
        };
        format!(
            "  {color}{mark}{RESET} {kind}{}{RESET} {target}",
            sanitize(name)
        )
    } else {
        format!("{prefix}{target}")
    };
    if !result.is_empty() {
        out.push_str(&if styled {
            format!("{DIM} → {result}{RESET}")
        } else {
            format!(" → {result}")
        });
    }
    out.push('\n');
    if matches!(name, "write_file" | "edit_file" | "delete_file") {
        out += &crate::file_diff::tool_previews(
            state,
            styled,
            columns,
            yes(&outcome["data"], "recursive"),
        );
    }
    state["_display"]["printed"] = json!(true);
    out
}

pub(super) fn browsing_summary(state: &Value, styled: bool) -> String {
    let d = &state["_display"];
    let mut parts = Vec::new();
    let reads = d["reads"].as_array().map_or(0, Vec::len);
    if reads > 0 {
        parts.push(format!("read {}", plural(reads as i64, "file", "files")));
    }
    for (key, one, many) in [
        ("searches", "search", "searches"),
        ("listings", "listing", "listings"),
        ("housekeeping", "agent check", "agent checks"),
    ] {
        if number(d, key) > 0 {
            parts.push(plural(number(d, key), one, many));
        }
    }
    if parts.is_empty() {
        return String::new();
    }
    if styled {
        format!("  {SUCCESS}✓{RESET}{DIM} {}{RESET}\n", parts.join(" · "))
    } else {
        format!("  ✓ {}\n", parts.join(" · "))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn tool_kind_colours_preserve_plain_rows_and_widths() {
        let ansi = regex::Regex::new("\x1b\\[[0-9;]*m").unwrap();
        for (name, colour) in [
            ("read_file", MUTED),
            ("list_files", MUTED),
            ("search_text", MUTED),
            ("git_inspect", MUTED),
            ("recall", MUTED),
            ("write_file", ACCENT),
            ("edit_file", ACCENT),
            ("delete_file", ACCENT),
            ("exec", EXEC),
            ("spawn", ""),
        ] {
            for columns in [24, 80] {
                let call = json!({"name":name,"arguments":r#"{"path":"long/path/to/a/file","argv":["printf","hello"]}"#});
                let outcome = json!({"ok":false,"code":"denied","message":"not allowed"});
                let styled = activity_text(&call, &outcome, &mut json!({}), true, columns);
                let plain = activity_text(&call, &outcome, &mut json!({}), false, columns);
                assert!(
                    styled.contains(&format!("{colour}{name}{RESET}")),
                    "{styled:?}"
                );
                assert!(styled.contains(&format!("{ERROR}✗{RESET}")));
                assert_eq!(ansi.replace_all(&styled, ""), plain);
                assert!(!plain.contains('\x1b'));
                assert!(width(styled.trim_end()) <= columns, "{styled:?}");
            }
        }
    }

    #[test]
    fn agent_activity_uses_named_rows_and_remembers_names_across_turns() {
        let mut state = json!({});
        for (name, arguments, data, expected) in [
            (
                "spawn",
                json!({"name":"research","task":"research task","authority":"write","context":{"files":["src"],"brief":"private context"}}),
                json!({"id":"t1","name":"research","authority":"write"}),
                "  ✓ spawn (write) research: \"research task\"\n",
            ),
            (
                "spawn",
                json!({"task":"review task","context":{}}),
                json!({"id":"t2","authority":"read"}),
                "  ✓ spawn (read) t2: \"review task\"\n",
            ),
            (
                "send",
                json!({"id":"t1","message":"check tests"}),
                json!({"id":"t1","name":"research"}),
                "  ✓ send research: \"check tests\"\n",
            ),
            (
                "wait",
                json!({"ids":["t1","t2"]}),
                json!({"statuses":[{"id":"t1","name":"research"},{"id":"t2"}]}),
                "",
            ),
            (
                "cancel",
                json!({"id":"t1"}),
                json!({"action":"cancel","id":"t1","name":""}),
                "  ✓ cancel research\n",
            ),
            (
                "dismiss",
                json!({"name":"research"}),
                json!({"action":"dismiss","id":"","name":"research"}),
                "",
            ),
        ] {
            let call = json!({"name":name,"arguments":arguments.to_string()});
            let outcome = json!({"ok":true,"effect":"none","data":data});
            assert_eq!(
                activity_text(&call, &outcome, &mut state, false, 0),
                expected
            );
            begin_turn(&mut state);
        }
        assert_eq!(state["_display"]["agents"], json!({"t1":"research"}));
        assert_eq!(browsing_summary(&state, false), "");
    }

    #[test]
    fn agent_rows_resolve_roster_receipts_and_thread_results_without_changing_them() {
        let mut state = json!({"agent_roster":[{"id":"t1","name":"research"}],"agent_receipts":[{"id":"t2","name":"review"}]});
        let original = state.clone();
        let call = json!({"name":"wait","arguments":r#"{"ids":["t1","t2","t3"]}"#});
        assert_eq!(
            activity_text(
                &call,
                &json!({"ok":true,"data":{"timed_out":true}}),
                &mut state,
                false,
                0
            ),
            "  ✓ wait research, review, t3 → timed out; agents still running\n"
        );
        for data in [
            json!([{"id":"t3","name":"tests"}]),
            json!({"threads":[{"id":"t3","name":"tests"}]}),
        ] {
            activity_text(
                &json!({"name":"threads","arguments":"{}"}),
                &json!({"ok":true,"data":data}),
                &mut state,
                false,
                0,
            );
            assert_eq!(
                activity_text(
                    &call,
                    &json!({"ok":true,"data":{"timed_out":true}}),
                    &mut state,
                    false,
                    0
                ),
                "  ✓ wait research, review, tests → timed out; agents still running\n"
            );
        }
        assert_eq!(state["agent_roster"], original["agent_roster"]);
        assert_eq!(state["agent_receipts"], original["agent_receipts"]);
    }

    #[test]
    fn agent_rows_keep_errors_timeouts_and_controls_visible_without_debug_arguments() {
        let mut state = json!({});
        for (name, arguments, outcome, expected) in [
            (
                "spawn",
                r#"{"task":"blocked","context":{"nested":[1,2]},"authority":"write"}"#,
                json!({"code":"spawn_denied","message":"read-only parent"}),
                "  ✗ spawn (write) agent: \"blocked\" → spawn_denied: read-only parent\n",
            ),
            (
                "send",
                "[]",
                json!({"code":"invalid_arguments","message":"one object required"}),
                "  ✗ send invalid arguments → invalid_arguments: one object required\n",
            ),
            (
                "wait",
                r#"{"ids":[{"bad":[1]}]}"#,
                json!({"code":"invalid_arguments","message":"expected strings"}),
                "  ✗ wait invalid arguments → invalid_arguments: expected strings\n",
            ),
            (
                "wait",
                r#"{"ids":["t1"],"timeout":0}"#,
                json!({"ok":true,"data":{"timed_out":true}}),
                "  ✓ wait t1 → timed out; agents still running\n",
            ),
            (
                "cancel",
                r#"{"name":"research"}"#,
                json!({"code":"not_executed","message":"run stopped"}),
                "  – cancel research → not run: run stopped\n",
            ),
            (
                "send",
                r#"{"name":"worker","message":"a\nb\u001b[2J\""}"#,
                json!({"ok":true}),
                "  ✓ send worker: \"a↵b\\\\x1b[2J\\\"\"\n",
            ),
        ] {
            let call = json!({"name":name,"arguments":arguments});
            assert_eq!(
                activity_text(&call, &outcome, &mut state, false, 0),
                expected
            );
        }
        let call = json!({"name":"send","arguments":json!({"name":"worker","message":"long message"}).to_string()});
        let row = activity_text(&call, &json!({"ok":true}), &mut state, true, 18);
        assert!(width(&row.trim_end()) <= 18, "{row}");
    }

    #[test]
    fn long_spawn_tasks_keep_authority_before_the_truncated_description() {
        for columns in [0, 80] {
            let mut state = json!({});
            let call = json!({"name":"spawn", "arguments":json!({"name":"worker", "task":"x".repeat(256), "authority":"write"}).to_string()});
            let row = activity_text(&call, &json!({"ok":true}), &mut state, false, columns);
            assert!(row.starts_with("  ✓ spawn (write) worker: \""), "{row}");
            assert!(row.contains('…'), "{row}");
            assert!(width(row.trim_end()) <= if columns == 0 { 170 } else { columns });
        }
    }

    #[test]
    fn successful_agent_housekeeping_is_counted_but_failures_and_timeouts_stay_visible() {
        let mut state = json!({});
        for name in ["wait", "dismiss", "threads", "reset"] {
            let call = json!({"name":name,"arguments":r#"{"ids":["t1"],"id":"t1"}"#});
            assert_eq!(
                activity_text(&call, &json!({"ok":true}), &mut state, false, 80),
                ""
            );
            assert!(activity_text(
                &call,
                &json!({"ok":false,"code":"denied"}),
                &mut state,
                false,
                80
            )
            .contains(name));
        }
        assert_eq!(browsing_summary(&state, false), "  ✓ 4 agent checks\n");
        let call = json!({"name":"wait","arguments":r#"{"ids":["t1"]}"#});
        assert!(activity_text(
            &call,
            &json!({"ok":true,"data":{"timed_out":true}}),
            &mut state,
            false,
            80
        )
        .contains("timed out"));
        assert_eq!(browsing_summary(&state, false), "  ✓ 4 agent checks\n");
        begin_turn(&mut state);
        assert_eq!(browsing_summary(&state, false), "");
    }

    #[test]
    fn echo_quotes_unicode_line_separators() {
        let mut state = json!({});
        let call = json!({"name":"echo","arguments":json!({"text":"a\u{2028}\u{2029}\n\t\"\\"}).to_string()});
        let out = activity_text(
            &call,
            &json!({"ok":true,"effect":"none"}),
            &mut state,
            false,
            0,
        );
        assert_eq!(out, "  ✓ echo \"a\\u2028\\u2029\\n\\t\\\"\\\\\"\n");
    }

    #[test]
    fn invalid_argument_activity_matches_reference() {
        let mut state = json!({});
        let outcome = json!({"ok":false,"code":"invalid_arguments","message":"unknown field \"unrecognized\"","effect":"none"});
        for (name, arguments, target) in [
            ("delete_file", r#"{"path":"f","unrecognized":true}"#, "f"),
            ("read_file", "[]", "[]"),
            ("read_file", r#"{"path":42}"#, "path=42"),
            (
                "read_file",
                r#"{"path":42.0,"timeout":1.0}"#,
                "path=42 timeout=1",
            ),
            (
                "read_file",
                r#"{"path":1e6,"timeout":0.00001}"#,
                "path=1e+06 timeout=1e-05",
            ),
            (
                "read_file",
                r#"{"path":42,"data":{"timeout":1.0},"values":[1.0,1.5]}"#,
                "data=map[timeout:1] path=42 values=[1 1.5]",
            ),
            ("read_file", r#"{"path":"f"} {}"#, r#"{"path":"f"} {}"#),
            ("echo", "null", "\"\""),
            ("search_text", "{}", "\"\" in "),
            (
                "exec",
                r#"{"argv":["printf","a b"],"cwd":"."}"#,
                "printf 'a b'",
            ),
        ] {
            let call = json!({"name":name,"arguments":arguments});
            assert_eq!(
                activity_text(&call, &outcome, &mut state, false, 0),
                format!(
                    "  ✗ {name} {target} → invalid_arguments: unknown field \"unrecognized\"\n"
                )
            );
        }
    }
    #[test]
    fn browsing_is_deduplicated_per_workspace_and_reset_per_turn() {
        let mut state = json!({});
        let call = json!({"name":"read_file","arguments":"{\"path\":\"f\"}"});
        for workspace in ["a", "a", "b"] {
            assert_eq!(
                activity_text(
                    &call,
                    &json!({"ok":true,"workspace":workspace}),
                    &mut state,
                    false,
                    0
                ),
                ""
            );
        }
        assert_eq!(browsing_summary(&state, false), "  ✓ read 2 files\n");
        begin_turn(&mut state);
        assert_eq!(browsing_summary(&state, false), "");
    }
    #[test]
    fn effects_commands_and_previews_keep_activity_order() {
        let mut state = json!({});
        begin_turn(&mut state);
        state["_display"]["file_changes"] = json!([{"old":"a\n","new":"b\n"}]);
        let call = json!({"name":"edit_file","arguments":"{\"path\":\"f\",\"old_text\":\"a\\n\",\"new_text\":\"b\\n\"}"});
        assert_eq!(
            activity_text(
                &call,
                &json!({"ok":true,"effect":"applied","data":{"changed":true,"edits":1}}),
                &mut state,
                false,
                0
            ),
            "  ✓ edit_file f → 1 edit\n      @@ -1 +1 @@\n         1      - a\n              1 + b\n"
        );
        assert_eq!(state["_display"]["recap"], json!(["changed f"]));
        let call = json!({"name":"exec","arguments":"{\"argv\":[\"sleep\",\"30\"]}"});
        assert_eq!(
            activity_text(
                &call,
                &json!({"ok":false,"code":"timeout","effect":"unknown","data":{"duration_ms":10000}}),
                &mut state,
                false,
                0
            ),
            "  ! exec sleep 30 → timed out after 10.0s; effects unknown\n"
        );
        let out = activity_text(
            &call,
            &json!({"code":"not_executed","message":"budget","effect":"none"}),
            &mut state,
            true,
            40,
        );
        assert!(out.contains("\x1b[2m–\x1b[0m"));
        assert!(out.ends_with("budget\x1b[0m\n"));
    }
}
