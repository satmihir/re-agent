use reagent::tools::{execute, ToolState};
use serde_json::json;

#[test]
fn duplicate_omitted_from_multiread_does_not_forget_shown_file() {
    let root = tempfile::tempdir().unwrap();
    let path = root.path().join("sample.txt");
    let content = format!("alpha {}\n", "x".repeat(20_000));
    std::fs::write(&path, &content).unwrap();
    let config = json!({"workspace": root.path()});
    let mut state = ToolState::new(&config).unwrap();
    let read = execute(
        &mut state,
        &config,
        "read_file",
        &json!({"paths":["sample.txt", "sample.txt"]}).to_string(),
    )
    .unwrap();
    assert_eq!(read["ok"], true, "{read}");
    assert_eq!(read["data"]["files"].as_array().unwrap().len(), 1);
    assert_eq!(read["data"]["omitted"], json!(["sample.txt"]));
    assert_eq!(
        read["data"]["files"][0]["lines"][0],
        content.trim_end_matches('\n')
    );
    let edited = execute(
        &mut state,
        &config,
        "edit_file",
        &json!({"path":"sample.txt","old_text":"alpha","new_text":"omega"}).to_string(),
    )
    .unwrap();
    assert_eq!(edited["ok"], true, "{edited}");
    assert_eq!(
        std::fs::read_to_string(path).unwrap(),
        content.replacen("alpha", "omega", 1)
    );
}
