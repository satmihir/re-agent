use serde_json::{json, Value};

const DEFAULT_INSTRUCTIONS: &str = include_str!("prompts/instructions.txt");
const AGENT_INSTRUCTIONS: &str = include_str!("prompts/agent_instructions.txt");
const FRICTION_INSTRUCTIONS: &str = include_str!("prompts/friction.txt");
const PROJECT_HEADING: &str = "\n# Project instructions (AGENTS.md)\n\n";

/// build_context assembles an independent, ordered model request from session data.
pub fn build_context(config: &Value, scope: Value, history: &[Value], tools: Value) -> Value {
    let mut req = json!({"scope": scope, "model":string(config,"model")});
    if config["fast"] == true && crate::catalog::supports_fast(config) {
        req["fast"] = true.into();
    }
    let effort = string(config, "reasoning_effort");
    if !effort.is_empty() {
        req["reasoning_effort"] = effort.into();
    }
    req["instructions"] = instructions(config).into();
    // append([]Entry(nil), history...) retains nil for an empty Go history.
    req["history"] = if history.is_empty() {
        Value::Null
    } else {
        model_history(history).into()
    };
    req["tools"] = tools;
    if let Some(prefix) = config.get("agent_prefix").filter(|v| v.is_object()) {
        req["instructions"] = string(prefix, "instructions").into();
        req["tools"] = prefix["tools"].clone();
        if prefix["cache_entries"]
            .as_array()
            .is_some_and(|v| !v.is_empty())
        {
            req["cache_entries"] = prefix["cache_entries"].clone();
        }
    }
    req
}

fn model_history(history: &[Value]) -> Vec<Value> {
    let mut assistant = None;
    history
        .iter()
        .map(|entry| {
            if entry["kind"] == "assistant" {
                assistant = Some(entry);
            } else if entry["kind"] != "tool" {
                assistant = None;
            }
            let mut shown = crate::outcome_view::view(entry.clone());
            if entry["kind"] == "tool" && entry["tool"]["name"] == "exec" {
                if let Some(args) = assistant.and_then(|a| matching_call(a, &entry["tool"])) {
                    deduplicate_argv(&mut shown, entry, &args);
                }
            }
            shown
        })
        .collect()
}

fn matching_call(assistant: &Value, tool: &Value) -> Option<Value> {
    let id = tool["call_id"].as_str().filter(|id| !id.is_empty())?;
    let calls: Vec<_> = assistant["assistant"]["blocks"]
        .as_array()?
        .iter()
        .filter(|b| b["kind"] == "tool_call" && b["call"]["call_id"] == id)
        .collect();
    if calls.len() != 1 || calls[0]["call"]["name"] != "exec" {
        return None;
    }
    let args: Value = serde_json::from_str(calls[0]["call"]["arguments"].as_str()?).ok()?;
    let native = &assistant["assistant"]["native"];
    let provider = native["provider"].as_str()?;
    let mut found = Vec::new();
    for item in native["items"].as_array()? {
        let item = crate::raw::parse(item).ok()?;
        let (kind, key, argument) = match provider {
            "anthropic.messages" => ("tool_use", "id", "input"),
            "openai.responses" => ("function_call", "call_id", "arguments"),
            "gemini.interactions" => ("function_call", "id", "arguments"),
            _ => return None,
        };
        if item["type"] == kind && item[key] == id {
            if item["name"] != "exec" {
                return None;
            }
            let parsed = if provider == "openai.responses" {
                serde_json::from_str(item[argument].as_str()?).ok()?
            } else {
                item[argument].clone()
            };
            found.push(parsed);
        }
    }
    if found.len() == 1 && found[0] == args {
        Some(args)
    } else {
        None
    }
}

fn deduplicate_argv(entry: &mut Value, original: &Value, args: &Value) {
    if args.get("then").is_some() || !args.is_object() {
        return;
    }
    let argv = if args.get("command").is_some() && args.get("argv").is_none() {
        let Some(command) = args["command"].as_str() else {
            return;
        };
        json!(["/bin/sh", "-c", "--", command])
    } else if args.get("command").is_none() {
        args["argv"].clone()
    } else {
        return;
    };
    let Some(argv) = argv.as_array() else {
        return;
    };
    if argv.is_empty()
        || !argv.iter().all(Value::is_string)
        || serde_json::to_string(argv).map_or(true, |s| s.len() < 128)
    {
        return;
    }
    let Some(data) = entry
        .get_mut("tool")
        .and_then(|t| t.get_mut("outcome"))
        .and_then(|o| o.get_mut("data"))
        .and_then(Value::as_object_mut)
    else {
        return;
    };
    if data.contains_key("steps")
        || data.contains_key("argv_from_call")
        || !data.contains_key("exit_code")
        || data.get("argv") != Some(&Value::Array(argv.clone()))
    {
        return;
    }
    let Ok(source) = crate::raw::parse(&original["tool"]["outcome"]["data"]) else {
        return;
    };
    let Some(source) = source.as_object() else {
        return;
    };
    if source.contains_key("steps")
        || source.contains_key("argv_from_call")
        || source.get("argv") != Some(&Value::Array(argv.clone()))
    {
        return;
    }
    data.shift_remove("argv");
    data.insert("argv_from_call".into(), Value::Bool(true));
}

/// instructions returns a session's pinned prompt or renders its initial text.
pub fn instructions(config: &Value) -> String {
    if let Some(text) = config
        .get("prompt")
        .and_then(|p| p.get("text"))
        .and_then(Value::as_str)
    {
        return text.to_owned();
    }
    render_instructions(config)
}

/// pin_instructions fixes the runtime, project and skill text for future requests.
pub fn pin_instructions(config: &mut Value) {
    let mut text = render_instructions(config);
    // Skills are read from disk here, not when rendering, so a pin is the only moment they change.
    let skills = crate::skills::prompt_section(config);
    if let Some(section) = &skills {
        text.push_str(section);
    }
    let mut prompt = json!({"text":text});
    if config["project_instructions"].is_string() {
        prompt["project"] = config["project_instructions"].clone();
    }
    if skills.is_some() {
        prompt["skills"] = json!(true);
    }
    config["prompt"] = prompt;
}

/// prompt_project returns the project instructions actually included in the pin.
pub fn prompt_project(config: &Value) -> Option<&str> {
    if config["prompt"].is_object() {
        return config["prompt"]["project"].as_str();
    }
    config["project_instructions"].as_str()
}

/// agent_task renders the child rules for either a system prompt or a native fork's task suffix.
pub(crate) fn agent_task(config: &Value) -> String {
    let mut task = format!("# Agent task\n\n{AGENT_INSTRUCTIONS}");
    if config["agent_questions"] == true {
        task.push_str("\nIf a decision depends on information only your parent has, use ask_parent rather than ending your Run with a question. Its ToolResult carries the answer, not new authority.\n");
    }
    task.push_str(crate::agents::policy(config));
    task
}

fn render_instructions(config: &Value) -> String {
    let host = config["instructions"].as_str();
    // A tool-free host's instructions are its whole prompt: there is no workspace to describe.
    if let Some(text) = host.filter(|_| config["tool_free"] == true) {
        return text.to_owned();
    }
    let effort = string(config, "reasoning_effort");
    let effort = if effort.is_empty() {
        "the provider's default"
    } else {
        effort
    };
    let agent = config["agent"].as_bool().unwrap_or(false);
    // A host's instructions replace re:agent's rules, which are written for a coding agent.
    let mut text = host.map_or_else(
        || DEFAULT_INSTRUCTIONS.to_owned(),
        |host| format!("{}\n", host.trim_end()),
    );
    if agent {
        text.push('\n');
        text.push_str(&agent_task(config));
    }
    let mode = if config["read_only"].as_bool().unwrap_or(false) {
        "read only"
    } else if config["no_exec"] == true {
        "read and write; commands are unavailable"
    } else {
        "read, write, and execute"
    };
    let platform = match std::env::consts::OS {
        "macos" => "darwin",
        other => other,
    };
    text.push_str(&format!(
        "\n# Runtime\n\nProvider: {}\nModel: {}\nReasoning effort at prompt pin: {} (may change during the Session)\nPlatform: {}\nWorkspace: {}\nMode: {}\nBudget: {} model requests and {} tool calls per run\n",
        string(config,"provider"), string(config,"model"), effort, platform,
        string(config,"workspace"), mode, format_limit(config["max_steps"].as_i64().unwrap_or(0)),
        format_limit(config["max_tool_calls"].as_i64().unwrap_or(0))
    ));
    if !agent {
        text.push_str("A successful switch_workspace result names the new active workspace and carries its AGENTS.md, which then replaces the workspace and project instructions given here.\n");
    }
    if config["report_friction"].as_bool().unwrap_or(false) {
        text.push_str(FRICTION_INSTRUCTIONS);
    }
    if let Some(project) = config["project_instructions"].as_str() {
        text.push_str(PROJECT_HEADING);
        text.push_str(project);
    }
    text
}

fn string<'a>(value: &'a Value, key: &str) -> &'a str {
    value[key].as_str().unwrap_or("")
}

/// format_limit names the unlimited sentinel in prompts and user interfaces.
pub fn format_limit(limit: i64) -> String {
    if limit == 0 {
        "unlimited".to_owned()
    } else {
        limit.to_string()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use sha2::{Digest, Sha256};

    #[test]
    fn exec_echo_requires_the_same_native_call_in_current_history() {
        let script = "echo 'quoted' \\\n".repeat(30);
        let args = json!({"argv":["sh","-c",script],"cwd":"."});
        let make_assistant = |provider: &str| {
            let item = match provider {
                "anthropic.messages" => {
                    json!({"type":"tool_use","id":"c","name":"exec","input":args})
                }
                "openai.responses" => {
                    json!({"type":"function_call","call_id":"c","name":"exec","arguments":args.to_string()})
                }
                _ => json!({"type":"function_call","id":"c","name":"exec","arguments":args}),
            };
            json!({"kind":"assistant","assistant":{"blocks":[{"kind":"tool_call","call":{"call_id":"c","name":"exec","arguments":args.to_string()}}],"native":{"provider":provider,"items":[crate::raw::new(item.to_string().as_bytes())]}}})
        };
        let result = json!({"kind":"tool","tool":{"call_id":"c","name":"exec","outcome":{"ok":false,"code":"timeout","message":"timed out","truncated":true,"data":{"argv":args["argv"],"exit_code":null,"stdout":"do not remove","timeout_ms":10000,"termination_reason":"timeout","extra":{"unchanged":true}}}}});
        for provider in [
            "anthropic.messages",
            "openai.responses",
            "gemini.interactions",
        ] {
            let assistant = make_assistant(provider);
            let req = build_context(
                &json!({}),
                json!({}),
                &[assistant.clone(), result.clone()],
                json!([]),
            );
            let data = &req["history"][1]["tool"]["outcome"]["data"];
            assert_eq!(data["argv_from_call"], true);
            assert!(data.get("argv").is_none());
            assert_eq!(data["stdout"], "do not remove");
            assert_eq!(data["timeout_ms"], 10000);
            assert_eq!(data["extra"]["unchanged"], true);
            let wire = match provider {
                "anthropic.messages" => crate::anthropic::encode_request(&req).unwrap(),
                "openai.responses" => crate::openai::encode_request(&req, false).unwrap(),
                _ => crate::gemini::encode_request(&req).unwrap(),
            };
            let wire = crate::types::json_string(&wire);
            assert!(wire.contains("argv_from_call"));
            assert!(wire.contains("do not remove"));
            assert!(wire.contains("quoted"));
            let mut restored = result.clone();
            restored["tool"]["outcome"]["data"] =
                crate::raw::new(result["tool"]["outcome"]["data"].to_string().as_bytes());
            let resumed = build_context(
                &json!({}),
                json!({}),
                &[assistant.clone(), restored],
                json!([]),
            );
            assert_eq!(
                crate::types::json_bytes(&req),
                crate::types::json_bytes(&resumed)
            );
            let mut mismatch = assistant.clone();
            mismatch["assistant"]["blocks"][0]["call"]["arguments"] = json!("{}");
            let mut missing_native = assistant.clone();
            missing_native["assistant"]["native"]["items"] = json!([]);
            let mut different_native = assistant.clone();
            let other = match provider {
                "anthropic.messages" => {
                    json!({"type":"tool_use","id":"c","name":"exec","input":{"argv":["wrong"]}})
                }
                "openai.responses" => {
                    json!({"type":"function_call","call_id":"c","name":"exec","arguments":"{\"argv\":[\"wrong\"]}"})
                }
                _ => {
                    json!({"type":"function_call","id":"c","name":"exec","arguments":{"argv":["wrong"]}})
                }
            };
            different_native["assistant"]["native"]["items"] = json!([other]);
            let mut duplicate_native = assistant.clone();
            let item = duplicate_native["assistant"]["native"]["items"][0].clone();
            duplicate_native["assistant"]["native"]["items"]
                .as_array_mut()
                .unwrap()
                .push(item);
            for history in [
                vec![result.clone()],
                vec![mismatch, result.clone()],
                vec![missing_native, result.clone()],
                vec![different_native, result.clone()],
                vec![duplicate_native, result.clone()],
            ] {
                let req = build_context(&json!({}), json!({}), &history, json!([]));
                assert_eq!(
                    req["history"].as_array().unwrap().last().unwrap()["tool"]["outcome"]["data"]
                        ["argv"],
                    args["argv"]
                );
            }
        }
    }

    #[test]
    fn exec_deduplication_falls_back_for_ambiguous_calls_and_chains() {
        let args = json!({"argv":["sh","-c","printf hi;".repeat(30)],"cwd":"."});
        let block = json!({"kind":"tool_call","call":{"call_id":"one","name":"exec","arguments":args.to_string()}});
        let item = json!({"type":"tool_use","id":"one","name":"exec","input":args});
        let assistant = json!({"kind":"assistant","assistant":{"blocks":[block],"native":{"provider":"anthropic.messages","items":[item]}}});
        let result = json!({"kind":"tool","tool":{"call_id":"one","name":"exec","outcome":{"ok":true,"data":{"argv":args["argv"],"exit_code":0,"cwd":"/work","resolved_executable":"/bin/sh","unknown":false,"stdout":"argv_from_call"}}}});
        let get = |history: Vec<Value>| {
            build_context(&json!({}), json!({}), &history, json!([]))["history"]
                .as_array()
                .unwrap()
                .last()
                .unwrap()["tool"]["outcome"]["data"]
                .clone()
        };
        let shown = get(vec![assistant.clone(), result.clone()]);
        let mut expected = crate::outcome_view::view(result.clone());
        let data = expected["tool"]["outcome"]["data"].as_object_mut().unwrap();
        data.shift_remove("argv");
        data.insert("argv_from_call".into(), Value::Bool(true));
        assert_eq!(shown, expected["tool"]["outcome"]["data"]);
        assert!(shown.get("cwd").is_none());
        assert!(shown.get("resolved_executable").is_none());
        assert!(shown.get("unknown").is_none());
        assert_eq!(shown["stdout"], "argv_from_call");
        let mut duplicate = assistant.clone();
        let block = duplicate["assistant"]["blocks"][0].clone();
        duplicate["assistant"]["blocks"]
            .as_array_mut()
            .unwrap()
            .push(block);
        let mut chain = result.clone();
        chain["tool"]["outcome"]["data"]["steps"] = json!([{"argv":args["argv"],"exit_code":0}]);
        let mut mismatch = result.clone();
        mismatch["tool"]["outcome"]["data"]["argv"] = json!(["different"]);
        for (a, r) in [
            (duplicate, result.clone()),
            (assistant.clone(), chain),
            (assistant.clone(), mismatch),
        ] {
            let expected = crate::outcome_view::view(r.clone());
            assert_eq!(get(vec![a, r]), expected["tool"]["outcome"]["data"]);
        }
        let gap = get(vec![assistant, json!({"kind":"summary"}), result.clone()]);
        assert_eq!(gap["argv"], args["argv"]);
    }

    #[test]
    fn parallel_exec_calls_match_their_own_ids() {
        let a = json!({"argv":["sh","-c","printf a;".repeat(40)],"cwd":"."});
        let b = json!({"argv":["sh","-c","printf b;".repeat(40)],"cwd":"."});
        let block = |id: &str, args: &Value| json!({"kind":"tool_call","call":{"call_id":id,"name":"exec","arguments":args.to_string()}});
        let native =
            |id: &str, args: &Value| json!({"type":"tool_use","id":id,"name":"exec","input":args});
        let assistant = json!({"kind":"assistant","assistant":{"blocks":[block("a", &a),block("b", &b)],"native":{"provider":"anthropic.messages","items":[native("a", &a),native("b", &b)]}}});
        let result = |id: &str, args: &Value| json!({"kind":"tool","tool":{"call_id":id,"name":"exec","outcome":{"ok":true,"data":{"argv":args["argv"],"exit_code":0}}}});
        let history = vec![assistant, result("a", &b), result("b", &b)];
        let req = build_context(&json!({}), json!({}), &history, json!([]));
        assert_eq!(
            req["history"][1]["tool"]["outcome"]["data"]["argv"],
            b["argv"]
        );
        assert_eq!(
            req["history"][2]["tool"]["outcome"]["data"]["argv_from_call"],
            true
        );
        assert_eq!(history[2]["tool"]["outcome"]["data"]["argv"], b["argv"]);
    }

    #[test]
    fn shell_command_deduplicates_only_exact_lowering() {
        let command = "printf 'quoted text'; ".repeat(20);
        let args = json!({"command":command,"cwd":"."});
        let assistant = json!({"kind":"assistant","assistant":{"blocks":[{"kind":"tool_call","call":{"call_id":"c","name":"exec","arguments":args.to_string()}}],"native":{"provider":"anthropic.messages","items":[{"type":"tool_use","id":"c","name":"exec","input":args}]}}});
        let dir = tempfile::tempdir().unwrap();
        let mut workspace =
            crate::workspace::Workspace::open(dir.path().to_str().unwrap()).unwrap();
        let outcome = crate::tool_exec::execute(&mut workspace, &json!({}), &args).unwrap();
        assert_eq!(
            outcome["data"]["argv"],
            json!(["/bin/sh", "-c", "--", command])
        );
        let result = json!({"kind":"tool","tool":{"call_id":"c","name":"exec","outcome":outcome}});
        let read = |r: Value| {
            build_context(&json!({}), json!({}), &[assistant.clone(), r], json!([]))["history"][1]
                ["tool"]["outcome"]["data"]
                .clone()
        };
        assert_eq!(read(result.clone())["argv_from_call"], true);
        let mut changed = result.clone();
        changed["tool"]["outcome"]["data"]["argv"][0] = json!("sh");
        assert_eq!(read(changed)["argv"][0], "sh");
    }

    #[test]
    fn argv_deduplication_keeps_existing_output_shaping() {
        let args = json!({"argv":["sh","-c","printf test;".repeat(30)],"cwd":"."});
        let assistant = json!({"kind":"assistant","assistant":{"blocks":[{"kind":"tool_call","call":{"call_id":"c","name":"exec","arguments":args.to_string()}}],"native":{"provider":"anthropic.messages","items":[{"type":"tool_use","id":"c","name":"exec","input":args}]}}});
        let stdout = (0..100)
            .map(|i| {
                format!(
                    "PASS case-{i:05}: input item {i}; expected=5; actual=5; contract preserved\n"
                )
            })
            .collect::<String>();
        let result = json!({"kind":"tool","tool":{"call_id":"c","name":"exec","outcome":{"ok":true,"code":"ok","truncated":false,"read_evidence":false,"data":{"argv":args["argv"],"exit_code":0,"signal":null,"termination_reason":null,"stdout":stdout,"stderr":"","stdout_truncated":false,"stderr_truncated":false,"output_may_be_incomplete":false,"encoding_replaced":false}}}});
        let expected = crate::outcome_view::view(result.clone());
        let req = build_context(&json!({}), json!({}), &[assistant, result], json!([]));
        let outcome = &req["history"][1]["tool"]["outcome"];
        assert_eq!(outcome["data"]["argv_from_call"], true);
        assert_eq!(
            outcome["data"]["stdout"],
            expected["tool"]["outcome"]["data"]["stdout"]
        );
        assert!(outcome["data"]["stdout"]
            .as_str()
            .unwrap()
            .contains("96 repetitive passing records omitted"));
        assert!(outcome.get("read_evidence").is_none());
    }

    #[test]
    fn embedded_prompts_match_reference_bytes() {
        assert_eq!(
            format!("{:x}", Sha256::digest(DEFAULT_INSTRUCTIONS.as_bytes())),
            "9ecc338fd12f620cd253d5ee8c00c633254b33b753a3d502e6b41dc124cdb3c6"
        );
        assert_eq!(
            format!("{:x}", Sha256::digest(AGENT_INSTRUCTIONS.as_bytes())),
            "b1bb5ab8f5ab36008461cae3559402d2a59ae8598264217d97b979255aa140be"
        );
    }

    #[test]
    fn question_guidance_is_pinned_only_for_enabled_children() {
        for agent in [false, true] {
            for enabled in [None, Some(false), Some(true)] {
                let mut config = json!({"agent":agent});
                if let Some(value) = enabled {
                    config["agent_questions"] = json!(value);
                }
                pin_instructions(&mut config);
                assert_eq!(
                    instructions(&config).contains("ask_parent"),
                    agent && enabled == Some(true)
                );
            }
        }
    }

    #[test]
    fn us_english_rule_reaches_root_and_agent_requests_across_providers() {
        for provider in ["openai", "anthropic"] {
            for agent in [false, true] {
                let config = json!({"provider":provider,"model":"example","agent":agent});
                let request = build_context(&config, json!({}), &[], json!([]));
                let instructions = request["instructions"].as_str().unwrap();
                assert!(instructions.contains(
                    "Use US English spelling (for example, color, behavior, and generalize) in responses and prose you write. Preserve quoted text and existing identifiers."
                ));
            }
        }
    }

    #[test]
    fn runtime_and_optional_sections_follow_reference_order() {
        let config = json!({"provider":"anthropic","model":"claude-haiku-4-5","reasoning_effort":"low","workspace":"/tmp/example","max_steps":20,"max_tool_calls":40});
        let plain = instructions(&config);
        let runtime = plain.split_once("# Runtime").unwrap().1;
        let platform = if cfg!(target_os = "macos") {
            "darwin"
        } else {
            std::env::consts::OS
        };
        assert_eq!(runtime, format!("\n\nProvider: anthropic\nModel: claude-haiku-4-5\nReasoning effort at prompt pin: low (may change during the Session)\nPlatform: {}\nWorkspace: /tmp/example\nMode: read, write, and execute\nBudget: 20 model requests and 40 tool calls per run\nA successful switch_workspace result names the new active workspace and carries its AGENTS.md, which then replaces the workspace and project instructions given here.\n", platform));
        let mut extra = config.clone();
        extra["report_friction"] = true.into();
        extra["project_instructions"] = "".into();
        assert_eq!(
            instructions(&extra),
            plain + FRICTION_INSTRUCTIONS + PROJECT_HEADING
        );
    }

    #[test]
    fn pin_survives_workspace_and_project_changes() {
        let mut config = json!({"workspace":"/one","project_instructions":"original"});
        pin_instructions(&mut config);
        let pinned = instructions(&config);
        config["workspace"] = "/two".into();
        config["project_instructions"] = "changed".into();
        assert_eq!(instructions(&config), pinned);
        assert_eq!(prompt_project(&config), Some("original"));
    }

    #[test]
    fn pin_lists_workspace_skills_after_project_instructions() {
        let workspace = tempfile::tempdir().unwrap();
        let folder = workspace.path().join(".agents/skills/pin-check-skill");
        std::fs::create_dir_all(&folder).unwrap();
        std::fs::write(
            folder.join("SKILL.md"),
            "---\ndescription: Check pins\n---\nBody\n",
        )
        .unwrap();
        let mut config = json!({"workspace":workspace.path(),"project_instructions":"rules"});
        pin_instructions(&mut config);
        let text = config["prompt"]["text"].as_str().unwrap();
        let (before, skills) = text.split_once("\n# Skills\n").unwrap();
        assert!(before.ends_with("rules"));
        assert!(skills.contains("- pin-check-skill: Check pins\n"));
        assert_eq!(config["prompt"]["skills"], true);
        config["no_project_instructions"] = json!(true);
        pin_instructions(&mut config);
        assert!(!instructions(&config).contains("pin-check-skill"));
        assert!(config["prompt"].get("skills").is_none());
    }

    #[test]
    fn fast_requests_require_an_enabled_supported_model() {
        for (provider, model, supported) in [
            ("openai", "gpt-6-luna", false),
            ("openai", "gpt-6.1-terra", true),
            ("openai", "gpt-6.1-sol", true),
            ("openai", "gpt-6.3-astra", true),
            ("anthropic", "claude-opus-5-5", true),
            ("anthropic", "claude-fable-5-2", true),
            ("anthropic", "claude-sonnet-5-5", false),
            ("anthropic", "claude-haiku-5-5", false),
            ("anthropic", "claude-opus-5-5-other", false),
            ("openai", "unknown", false),
            ("scripted", "gpt-6.1-sol", false),
            ("scripted", "scripted", false),
        ] {
            let mut config = json!({"provider":provider,"model":model});
            let plain = build_context(&config, json!({}), &[], json!([]));
            assert!(plain.get("fast").is_none());
            for fast in [json!(false), Value::Null, json!("true"), json!(1)] {
                config["fast"] = fast;
                assert_eq!(
                    crate::types::json_bytes(&build_context(&config, json!({}), &[], json!([]))),
                    crate::types::json_bytes(&plain)
                );
            }
            config["fast"] = true.into();
            let request = build_context(&config, json!({}), &[], json!([]));
            assert_eq!(request.get("fast"), supported.then_some(&json!(true)));
            if !supported {
                assert_eq!(request, plain);
            }
        }
    }

    #[test]
    fn context_copies_history_and_respects_inherited_prefix() {
        let config = json!({"model":"m","agent_prefix":{"instructions":"inherited","tools":[],"cache_entries":[2]}});
        let mut history = vec![json!({"kind":"user","user":{"text":"task"}})];
        let req = build_context(
            &config,
            json!({"session_id":"s","run_id":"r","step":1}),
            &history,
            json!([]),
        );
        history.clear();
        assert_eq!(req["history"].as_array().unwrap().len(), 1);
        assert_eq!(req["instructions"], "inherited");
        assert_eq!(req["cache_entries"], json!([2]));
        assert!(req.get("reasoning_effort").is_none());
        let agent = instructions(&json!({"agent":true,"read_only":true}));
        assert!(agent.contains("# Agent task\n\n"));
        assert!(agent.contains("Mode: read only\nBudget: unlimited"));
        assert!(!agent.contains("A successful switch_workspace result"));
    }
}
