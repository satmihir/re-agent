use reagent::{tool_exec, workspace::Workspace};
use serde_json::json;

#[test]
fn exec_preserves_utf8_across_capture_boundary() {
    let dir = tempfile::tempdir().unwrap();
    let mut workspace = Workspace::open(dir.path().to_str().unwrap()).unwrap();
    for (stream, redirect) in [("stdout", ""), ("stderr", "1>&2")] {
        let command = format!(
            "awk 'BEGIN {{ for (i=0; i<16383; i++) printf \"a\"; printf \"\\303\\251\" }}' {redirect}"
        );
        let result =
            tool_exec::execute(&mut workspace, &json!({}), &json!({"command": command})).unwrap();
        assert_eq!(result["ok"], true, "{result}");
        assert_eq!(result["data"][stream], format!("{}é", "a".repeat(16383)));
        assert_eq!(result["data"]["encoding_replaced"], false);
        assert_eq!(result["data"][format!("{stream}_truncated")], false);
    }
}
