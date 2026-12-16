use serde_json::{Map, Value};

/// view returns a history entry as the model sees it: tool outcomes without fields that hold
/// only their default (an empty message, false, null, an echo of the call's own arguments).
/// The transcript, trace and checkpoint keep the full outcome; failures, signals, timeouts,
/// truncation and replaced encoding always stay visible because they are never the default.
pub(crate) fn view(mut entry: Value) -> Value {
    let name = entry["tool"]["name"].as_str().unwrap_or("").to_owned();
    let outcome = entry
        .get_mut("tool")
        .and_then(|tool| tool.get_mut("outcome"))
        .and_then(Value::as_object_mut);
    let Some(outcome) = outcome else {
        return entry;
    };
    envelope(outcome);
    if !matches!(name.as_str(), "exec" | "edit_file" | "write_file") {
        return entry;
    }
    // A restored outcome keeps its data as raw bytes; parsing them keeps the view the same
    // across a resume, and so keeps the cached request prefix.
    if let Some(data) = outcome.get_mut("data") {
        if let Ok(parsed) = crate::raw::parse(data) {
            *data = parsed;
        }
    }
    let Some(data) = outcome.get_mut("data").and_then(Value::as_object_mut) else {
        return entry;
    };
    match name.as_str() {
        "exec" => commands(data),
        "edit_file" | "write_file" => {
            if let Some(check) = data.get_mut("check").and_then(Value::as_object_mut) {
                envelope(check);
                if let Some(data) = check.get_mut("data").and_then(Value::as_object_mut) {
                    commands(data);
                }
            }
            receipt(data);
            if let Some(files) = data.get_mut("files").and_then(Value::as_array_mut) {
                files
                    .iter_mut()
                    .filter_map(Value::as_object_mut)
                    .for_each(receipt);
            }
        }
        _ => {}
    }
    entry
}

/// receipt drops the before digest, which the model read, and a lone edit count already in edits.
fn receipt(data: &mut Map<String, Value>) {
    data.shift_remove("before_sha256");
    if data.get("changed").is_some_and(|c| c == true) {
        data.shift_remove("changed");
    }
    if data
        .get("edit_counts")
        .and_then(Value::as_array)
        .is_some_and(|c| c.len() == 1)
    {
        data.shift_remove("edit_counts");
    }
}

fn envelope(outcome: &mut Map<String, Value>) {
    if outcome.get("message").is_some_and(|m| m == "") {
        outcome.shift_remove("message");
    }
    if outcome.get("truncated").is_some_and(|t| t == false) {
        outcome.shift_remove("truncated");
    }
}

/// commands compacts exec data: one command, or a chain's steps.
fn commands(data: &mut Map<String, Value>) {
    match data.get_mut("steps").and_then(Value::as_array_mut) {
        Some(steps) => steps
            .iter_mut()
            .filter_map(Value::as_object_mut)
            .for_each(command),
        None => command(data),
    }
}

/// command drops one command's default metadata, keeping argv, exit_code and any output.
fn command(data: &mut Map<String, Value>) {
    data.shift_remove("resolved_executable");
    data.shift_remove("cwd");
    if data
        .get("termination_reason")
        .is_none_or(|r| r != "timeout")
    {
        data.shift_remove("timeout_ms");
    }
    for stream in ["stdout", "stderr"] {
        if data
            .get(&format!("{stream}_truncated"))
            .is_none_or(|t| t != true)
        {
            data.shift_remove(&format!("{stream}_bytes_seen"));
        }
    }
    data.retain(|key, value| {
        key == "exit_code" || !(value.is_null() || *value == false || *value == "")
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn tool(name: &str, outcome: Value) -> Value {
        json!({"kind":"tool","tool":{"call_id":"c","name":name,"outcome":outcome}})
    }

    #[test]
    fn defaults_leave_the_view_but_failures_and_truncation_stay() {
        let base = json!({"argv":["pytest","-q"],"resolved_executable":"/usr/bin/pytest","cwd":".","exit_code":0,"signal":null,"stdout":"1 passed","stderr":"","stdout_bytes_seen":8,"stderr_bytes_seen":0,"stdout_truncated":false,"stderr_truncated":false,"output_may_be_incomplete":false,"encoding_replaced":false,"duration_ms":40,"timeout_ms":120000,"termination_reason":null});
        let ok = json!({"workspace":"/w","ok":true,"code":"ok","message":"","data":base,"truncated":false,"effect":"applied"});
        assert_eq!(
            view(tool("exec", ok))["tool"]["outcome"],
            json!({"workspace":"/w","ok":true,"code":"ok","data":{"argv":["pytest","-q"],"exit_code":0,"stdout":"1 passed","duration_ms":40},"effect":"applied"})
        );
        let mut timed_out = base.clone();
        for (key, value) in [
            ("exit_code", json!(null)),
            ("signal", json!("killed")),
            ("stdout_truncated", json!(true)),
            ("stdout_bytes_seen", json!(90000)),
            ("termination_reason", json!("timeout")),
        ] {
            timed_out[key] = value;
        }
        let failed = json!({"ok":false,"code":"timeout","message":"timed out","data":{"steps":[timed_out]},"truncated":true,"effect":"unknown"});
        let shown = view(tool("exec", failed))["tool"]["outcome"].clone();
        assert_eq!(
            (shown["message"].clone(), shown["truncated"].clone()),
            (json!("timed out"), json!(true))
        );
        assert_eq!(
            shown["data"]["steps"][0],
            json!({"argv":["pytest","-q"],"exit_code":null,"signal":"killed","stdout":"1 passed","stdout_bytes_seen":90000,"stdout_truncated":true,"duration_ms":40,"timeout_ms":120000,"termination_reason":"timeout"})
        );
        let edit = json!({"ok":true,"code":"ok","message":"","data":{"operation":"update","path":"a","changed":true,"before_sha256":"b","after_sha256":"a","size_bytes":3,"edits":1,"edit_counts":[1]},"truncated":false,"effect":"applied"});
        assert_eq!(
            view(tool("edit_file", edit))["tool"]["outcome"]["data"],
            json!({"operation":"update","path":"a","after_sha256":"a","size_bytes":3,"edits":1})
        );
        let user = json!({"kind":"user","user":{"text":"hi"}});
        assert_eq!(view(user.clone()), user);
    }
}
