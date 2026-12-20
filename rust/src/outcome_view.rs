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
    if !matches!(name.as_str(), "exec" | "edit_file" | "write_file") {
        envelope(outcome);
        return entry;
    }
    let successful = outcome.get("ok") == Some(&Value::Bool(true))
        && outcome.get("truncated") == Some(&Value::Bool(false));
    let legacy_evidence = if name == "exec" {
        outcome.shift_remove("read_evidence")
    } else {
        None
    };
    envelope(outcome);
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
        "exec" => {
            let evidence = data.shift_remove("read_evidence");
            let known_no_evidence = match (legacy_evidence, evidence) {
                (None, Some(Value::Bool(false))) | (Some(Value::Bool(false)), None) => true,
                (Some(Value::Bool(false)), Some(Value::Bool(false))) => true,
                _ => false,
            };
            commands(data, successful && known_no_evidence);
        }
        "edit_file" | "write_file" => {
            if let Some(check) = data.get_mut("check").and_then(Value::as_object_mut) {
                let check_ok = successful
                    && check.get("ok") == Some(&Value::Bool(true))
                    && check.get("truncated") == Some(&Value::Bool(false));
                envelope(check);
                if let Some(data) = check.get_mut("data").and_then(Value::as_object_mut) {
                    commands(data, check_ok);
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
fn commands(data: &mut Map<String, Value>, can_shape: bool) {
    match data.get_mut("steps").and_then(Value::as_array_mut) {
        Some(steps) => steps
            .iter_mut()
            .filter_map(Value::as_object_mut)
            .for_each(|step| command(step, can_shape)),
        None => command(data, can_shape),
    }
}

/// command drops one command's default metadata, keeping argv, exit_code and any output.
fn command(data: &mut Map<String, Value>, can_shape: bool) {
    if can_shape
        && data.get("exit_code") == Some(&Value::from(0))
        && data.get("signal") == Some(&Value::Null)
        && data.get("termination_reason") == Some(&Value::Null)
        && [
            "stdout_truncated",
            "stderr_truncated",
            "output_may_be_incomplete",
            "encoding_replaced",
        ]
        .iter()
        .all(|key| data.get(*key) == Some(&Value::Bool(false)))
        && data.get("stderr").and_then(Value::as_str) == Some("")
    {
        if let Some(stdout) = data.get_mut("stdout") {
            if let Some(text) = stdout.as_str().and_then(compact_pass_records) {
                *stdout = Value::String(text);
            }
        }
    }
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

// Collapse only runs with identical text and numeric columns that are constant or count up by one.
fn pass_record(line: &str) -> Option<(Vec<&str>, Vec<u64>)> {
    if !line.starts_with("PASS ") || !line.ends_with('\n') {
        return None;
    }
    let lower = line.to_ascii_lowercase();
    if ["fail", "error", "warn", "skip", "unexpected"]
        .iter()
        .any(|s| lower.contains(s))
    {
        return None;
    }
    let mut text = Vec::new();
    let mut numbers = Vec::new();
    let bytes = line.as_bytes();
    let mut start = 0;
    let mut i = 0;
    while i < bytes.len() {
        if !bytes[i].is_ascii_digit() {
            i += 1;
            continue;
        }
        text.push(&line[start..i]);
        let number_start = i;
        while i < bytes.len() && bytes[i].is_ascii_digit() {
            i += 1;
        }
        numbers.push(line[number_start..i].parse().ok()?);
        start = i;
    }
    text.push(&line[start..]);
    Some((text, numbers))
}

fn compact_pass_records(stdout: &str) -> Option<String> {
    if stdout.len() < 4096 {
        return None;
    }
    let lines: Vec<_> = stdout.split_inclusive('\n').collect();
    let mut result = String::with_capacity(stdout.len());
    let mut i = 0;
    let mut changed = false;
    while i < lines.len() {
        let Some((template, first)) = pass_record(lines[i]) else {
            result.push_str(lines[i]);
            i += 1;
            continue;
        };
        let mut end = i + 1;
        let mut increments: Option<Vec<u64>> = None;
        let mut previous = first;
        while end < lines.len() {
            let Some((parts, numbers)) = pass_record(lines[end]) else {
                break;
            };
            if parts != template || numbers.len() != previous.len() {
                break;
            }
            let deltas: Option<Vec<_>> = numbers
                .iter()
                .zip(&previous)
                .map(|(n, p)| n.checked_sub(*p).filter(|d| *d <= 1))
                .collect();
            let Some(deltas) = deltas else { break };
            if increments
                .as_ref()
                .is_some_and(|expected| *expected != deltas)
            {
                break;
            }
            increments = Some(deltas);
            previous = numbers;
            end += 1;
        }
        let count = end - i;
        if count >= 16 && increments.as_ref().is_some_and(|d| d.contains(&1)) {
            result.push_str(lines[i]);
            result.push_str(lines[i + 1]);
            result.push_str(&format!(
                "[{} repetitive passing records omitted]\n",
                count - 4
            ));
            result.push_str(lines[end - 2]);
            result.push_str(lines[end - 1]);
            changed = true;
        } else {
            for line in &lines[i..end] {
                result.push_str(line);
            }
        }
        i = end;
    }
    changed.then_some(result)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn tool(name: &str, outcome: Value) -> Value {
        json!({"kind":"tool","tool":{"call_id":"c","name":name,"outcome":outcome}})
    }

    fn verbose() -> String {
        let mut text = String::from("starting checks\n");
        for i in 0..100 {
            text.push_str(&format!(
                "PASS case-{i:05}: input item {i}; expected=5; actual=5; contract preserved\n"
            ));
        }
        text.push_str("All 100 checks passed\n");
        text
    }

    fn success() -> Value {
        json!({"ok":true,"code":"ok","truncated":false,"read_evidence":false,"data":{
            "argv":["test"],"exit_code":0,"signal":null,"termination_reason":null,
            "stdout":verbose(),"stderr":"","stdout_truncated":false,"stderr_truncated":false,
            "output_may_be_incomplete":false,"encoding_replaced":false}})
    }

    #[test]
    fn repeated_passing_records_are_compacted_only_in_the_model_view() {
        let full = success();
        let shown = view(tool("exec", full.clone()));
        let stdout = shown["tool"]["outcome"]["data"]["stdout"].as_str().unwrap();
        assert!(stdout.contains("96 repetitive passing records omitted"));
        assert!(stdout.contains("case-00000") && stdout.contains("case-00099"));
        assert!(stdout.contains("All 100 checks passed"));
        assert_eq!(full["data"]["stdout"], verbose());
        for name in ["edit_file", "write_file"] {
            let checked = json!({"ok":true,"truncated":false,"data":{"check":full}});
            let shown = view(tool(name, checked));
            assert!(shown["tool"]["outcome"]["data"]["check"]["data"]["stdout"]
                .as_str()
                .unwrap()
                .contains("96 repetitive passing records omitted"));
        }
    }

    #[test]
    fn evidence_metadata_does_not_change_unshaped_provider_requests() {
        for (evidence, short, failed) in [
            (false, true, false),
            (true, false, false),
            (false, false, true),
        ] {
            let mut outcome = success();
            outcome
                .as_object_mut()
                .unwrap()
                .shift_remove("read_evidence");
            if short {
                outcome["data"]["stdout"] = json!("short output\n");
            }
            if failed {
                outcome["ok"] = json!(false);
            }
            let baseline = tool("exec", outcome.clone());
            outcome["data"]["read_evidence"] = json!(evidence);
            let candidate = tool("exec", outcome);
            let request = |entry| {
                crate::context::build_context(
                    &json!({"model":"test"}),
                    json!({}),
                    &[entry],
                    json!([]),
                )
            };
            let before = request(baseline);
            let after = request(candidate);
            for provider in ["anthropic", "openai", "gemini"] {
                let encode = |request: &Value| {
                    match provider {
                        "anthropic" => crate::anthropic::encode_request(request),
                        "openai" => crate::openai::encode_request(request, false),
                        _ => crate::gemini::encode_request(request),
                    }
                    .unwrap()
                };
                assert_eq!(
                    crate::types::json_bytes(&encode(&before)),
                    crate::types::json_bytes(&encode(&after)),
                    "{provider}"
                );
            }
        }
    }

    #[test]
    fn failed_chain_and_failed_embedded_check_keep_all_records() {
        let full = success();
        let mut failed_step = full["data"].clone();
        failed_step["exit_code"] = json!(1);
        let chain =
            json!({"ok":false,"truncated":false,"data":{"steps":[full["data"], failed_step]}});
        let shown = view(tool("exec", chain.clone()));
        for step in shown["tool"]["outcome"]["data"]["steps"]
            .as_array()
            .unwrap()
        {
            assert_eq!(step["stdout"], verbose());
        }
        let checked = json!({"ok":false,"truncated":false,"data":{"check":chain}});
        let shown = view(tool("edit_file", checked));
        assert_eq!(
            shown["tool"]["outcome"]["data"]["check"]["data"]["steps"][0]["stdout"],
            verbose()
        );
    }

    #[test]
    fn cat_of_repetitive_file_remains_visible_and_authorizes_edit() {
        let dir = tempfile::tempdir().unwrap();
        let content = verbose();
        std::fs::write(dir.path().join("records"), &content).unwrap();
        let mut workspace =
            crate::workspace::Workspace::open(dir.path().to_str().unwrap()).unwrap();
        let outcome = crate::tool_exec::execute(
            &mut workspace,
            &json!({}),
            &json!({"argv":["cat", "records"], "cwd":"."}),
        )
        .unwrap();
        assert_eq!(outcome["read_evidence"], true);
        let shown = view(tool("exec", outcome));
        assert_eq!(shown["tool"]["outcome"]["data"]["stdout"], content);
        assert!(shown["tool"]["outcome"].get("read_evidence").is_none());
        let edit = crate::tool_files::execute(
            &mut workspace,
            &json!({}),
            "edit_file",
            &json!({"path":"records","old_text":"starting checks","new_text":"started"}),
        )
        .unwrap();
        assert_eq!(edit["ok"], true, "{edit}");
    }

    #[test]
    fn uncertain_failed_or_read_evidence_results_keep_stdout() {
        let base = success();
        let mut variants = vec![];
        let mut legacy = base.clone();
        legacy
            .as_object_mut()
            .unwrap()
            .shift_remove("read_evidence");
        variants.push(legacy);
        for (outer, inner) in [
            (json!(false), json!(true)),
            (json!(true), json!(false)),
            (json!(false), json!("false")),
        ] {
            let mut v = base.clone();
            v["read_evidence"] = outer;
            v["data"]["read_evidence"] = inner;
            variants.push(v);
        }
        for (key, value) in [
            ("ok", json!(false)),
            ("truncated", json!(true)),
            ("read_evidence", json!(true)),
        ] {
            let mut v = base.clone();
            v[key] = value;
            variants.push(v);
        }
        for (key, value) in [
            ("exit_code", json!(1)),
            ("signal", json!("killed")),
            ("termination_reason", json!("timeout")),
            ("stdout_truncated", json!(true)),
            ("stderr_truncated", json!(true)),
            ("output_may_be_incomplete", json!(true)),
            ("encoding_replaced", json!(true)),
            ("stderr", json!("warning")),
        ] {
            let mut v = base.clone();
            v["data"][key] = value;
            variants.push(v);
        }
        for v in variants {
            let shown = view(tool("exec", v));
            assert_eq!(shown["tool"]["outcome"]["data"]["stdout"], verbose());
        }
        let mut anomalous = verbose();
        anomalous = anomalous.replace("case-00050", "case-00050 WARNING");
        let mut v = base;
        v["data"]["stdout"] = json!(anomalous);
        let shown = view(tool("exec", v));
        assert!(shown["tool"]["outcome"]["data"]["stdout"]
            .as_str()
            .unwrap()
            .contains("WARNING"));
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
