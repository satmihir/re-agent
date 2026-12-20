use reagent::tools::{execute, ToolState};
use serde_json::json;

#[test]
fn invalid_unicode_regex_returns_an_error_and_the_next_search_works() {
    let directory = tempfile::tempdir().unwrap();
    std::fs::write(directory.path().join("text"), "ordinary text\n").unwrap();
    let config = json!({"workspace":directory.path()});
    let mut state = ToolState::new(&config).unwrap();
    for query in ["\\é", "[\\界]"] {
        let args = json!({"path":".","query":query,"regex":true}).to_string();
        let result = execute(&mut state, &config, "search_text", &args).unwrap();
        assert_eq!(result["code"], "invalid_arguments", "{result}");
    }
    let result = execute(
        &mut state,
        &config,
        "search_text",
        r#"{"path":".","query":"ordinary"}"#,
    )
    .unwrap();
    assert_eq!(result["ok"], true, "{result}");
    assert_eq!(result["data"]["matches"][0]["line"], 1);
}

#[test]
fn long_line_previews_center_matches_and_record_only_visible_evidence() {
    let directory = tempfile::tempdir().unwrap();
    let file = directory.path().join("a.txt");
    let other = directory.path().join("b.txt");
    let line = format!("{}needle{}", "界\"\\".repeat(500), "界".repeat(700));
    std::fs::write(&file, &line).unwrap();
    std::fs::write(&other, format!("{}needle", "x".repeat(2000))).unwrap();
    let config = json!({"workspace": directory.path()});
    let mut state = ToolState::new(&config).unwrap();
    let search = execute(
        &mut state,
        &config,
        "search_text",
        &json!({"path":".","query":"needle","max_results":1}).to_string(),
    )
    .unwrap();
    let item = &search["data"]["matches"][0];
    assert_eq!(item["path"], "a.txt");
    assert_eq!(item["preview_truncated"], true);
    assert_eq!(item["edit_ready"], true);
    let start = item["preview_start_byte"].as_u64().unwrap() as usize;
    let end = item["preview_end_byte"].as_u64().unwrap() as usize;
    assert!(end - start <= 1024);
    assert_eq!(item["text"], &line[start..end]);
    assert!(item["text"].as_str().unwrap().contains("needle"));
    assert_eq!(search["data"]["complete"], false);
    let unseen = execute(
        &mut state,
        &config,
        "edit_file",
        &json!({"path":"b.txt","old_text":"needle","new_text":"changed"}).to_string(),
    )
    .unwrap();
    assert_eq!(unseen["ok"], false, "{unseen}");
    let edited = execute(
        &mut state,
        &config,
        "edit_file",
        &json!({"path":"a.txt","old_text":"needle","new_text":"changed"}).to_string(),
    )
    .unwrap();
    assert_eq!(edited["ok"], true, "{edited}");
    let second = execute(
        &mut state,
        &config,
        "search_text",
        &json!({"path":"a.txt","query":"changed"}).to_string(),
    )
    .unwrap();
    assert_eq!(second["data"]["matches"][0]["edit_ready"], true);
    std::fs::write(&file, format!("{line}external")).unwrap();
    let stale = execute(
        &mut state,
        &config,
        "edit_file",
        &json!({"path":"a.txt","old_text":"needle","new_text":"changed"}).to_string(),
    )
    .unwrap();
    assert_eq!(stale["code"], "stale_file", "{stale}");
}

#[test]
fn long_literal_and_regex_previews_allow_safe_targeted_followups() {
    let directory = tempfile::tempdir().unwrap();
    let long_query = format!("é{}", "x".repeat(1400));
    let line = format!("{}{}{}", "界".repeat(500), long_query, "\\\"".repeat(2000));
    std::fs::write(directory.path().join("a"), &line).unwrap();
    let config = json!({"workspace": directory.path()});
    let mut state = ToolState::new(&config).unwrap();
    let result = execute(
        &mut state,
        &config,
        "search_text",
        &json!({"path":"a","query":long_query}).to_string(),
    )
    .unwrap();
    let item = &result["data"]["matches"][0];
    assert_eq!(item["edit_ready"], false);
    assert_eq!(
        item["match_end_byte"].as_u64().unwrap() - item["match_start_byte"].as_u64().unwrap(),
        long_query.len() as u64
    );
    let refused = execute(
        &mut state,
        &config,
        "edit_file",
        &json!({"path":"a","old_text":long_query,"new_text":"replacement"}).to_string(),
    )
    .unwrap();
    assert_eq!(refused["ok"], false, "{refused}");
    let requested = 1501;
    let next = execute(
        &mut state,
        &config,
        "search_text",
        &json!({"path":"a","query":"x+","regex":true,"preview_start_byte":requested}).to_string(),
    )
    .unwrap();
    assert_eq!(next["ok"], true, "{next}");
    let item = &next["data"]["matches"][0];
    let start = item["preview_start_byte"].as_u64().unwrap() as usize;
    let end = item["preview_end_byte"].as_u64().unwrap() as usize;
    assert!(start <= requested);
    assert_eq!(item["text"], &line[start..end]);
    assert_eq!(item["edit_ready"], false);
    assert_eq!(next["data"]["complete"], true);
}

#[test]
fn result_budget_never_authorizes_unreturned_matches() {
    let directory = tempfile::tempdir().unwrap();
    for i in 0..12 {
        std::fs::write(
            directory.path().join(format!("{i:02}.txt")),
            format!("{}needle{}", "\u{1}".repeat(900), "\u{1}".repeat(900)),
        )
        .unwrap();
    }
    let config = json!({"workspace": directory.path()});
    let mut state = ToolState::new(&config).unwrap();
    let result = execute(
        &mut state,
        &config,
        "search_text",
        r#"{"path":".","query":"needle"}"#,
    )
    .unwrap();
    assert_eq!(result["data"]["complete"], false, "{result}");
    assert_eq!(result["data"]["stop_reason"], "result_bytes");
    let shown = result["data"]["matches"].as_array().unwrap();
    assert!(!shown.is_empty() && shown.len() < 12);
    let last = shown.last().unwrap()["path"].as_str().unwrap();
    let success = execute(
        &mut state,
        &config,
        "edit_file",
        &json!({"path":last,"old_text":"needle","new_text":"updated"}).to_string(),
    )
    .unwrap();
    assert_eq!(success["ok"], true, "{success}");
    let refused = execute(
        &mut state,
        &config,
        "edit_file",
        r#"{"path":"11.txt","old_text":"needle","new_text":"updated"}"#,
    )
    .unwrap();
    assert_eq!(refused["ok"], false, "{refused}");
}
