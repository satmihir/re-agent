use reagent::{
    tool_exec,
    tools::{execute, ToolState},
    workspace::Workspace,
};
use serde_json::json;
use std::time::{Duration, Instant};

#[test]
fn exec_omitted_counts_measure_original_bytes_after_lossy_output_trimming() {
    let dir = tempfile::tempdir().unwrap();
    let mut workspace = Workspace::open(dir.path().to_str().unwrap()).unwrap();
    for (octal, bytes, replaced) in [
        ("\\377A", vec![0xff, b'A'], true),
        ("\\303\\251\\001", vec![0xc3, 0xa9, 1], false),
    ] {
        let source = bytes.repeat(14_000);
        let command = format!("awk 'BEGIN {{ for (i=0; i<14000; i++) printf \"{octal}\" }}'");
        let foreground =
            tool_exec::execute(&mut workspace, &json!({}), &json!({"command": command})).unwrap();
        let config = json!({"workspace":dir.path(), "background_exec":true});
        let mut state = ToolState::new(&config).unwrap();
        let start = execute(
            &mut state,
            &config,
            "exec",
            &json!({"command": command, "background":true}).to_string(),
        )
        .unwrap();
        assert_eq!(start["ok"], true, "{start}");
        let id = start["data"]["id"].as_str().unwrap();
        let deadline = Instant::now() + Duration::from_secs(10);
        let background = loop {
            let status = execute(
                &mut state,
                &config,
                "exec_job",
                &json!({"operation":"status", "id":id}).to_string(),
            )
            .unwrap();
            if !status["data"]["outcome"].is_null() {
                break status["data"]["outcome"].clone();
            }
            assert!(Instant::now() < deadline, "job did not finish");
            std::thread::sleep(Duration::from_millis(1));
        };
        for result in [foreground, background] {
            assert_eq!(result["ok"], true, "{result}");
            assert_eq!(result["data"]["stdout_bytes_seen"], source.len());
            assert_eq!(result["data"]["encoding_replaced"], replaced);
            assert_eq!(result["data"]["stdout_truncated"], true);
            assert!(serde_json::to_vec(&result).unwrap().len() <= 32768);
            let text = result["data"]["stdout"].as_str().unwrap();
            let (head, rest) = text.split_once("\n…[").expect("missing omission marker");
            let (count, tail) = rest.split_once(" bytes omitted]…\n").unwrap();
            let omitted: usize = count.parse().unwrap();
            let recover = |text: &str| -> Vec<u8> {
                if replaced {
                    text.chars()
                        .map(|c| match c {
                            '�' => 0xff,
                            'A' => b'A',
                            _ => panic!("unexpected {c:?}"),
                        })
                        .collect()
                } else {
                    text.as_bytes().to_vec()
                }
            };
            let head = recover(head);
            let tail = recover(tail);
            assert_eq!(&source[..head.len()], head);
            assert_eq!(&source[source.len() - tail.len()..], tail);
            assert_eq!(
                head.len() + omitted + tail.len(),
                source.len(),
                "{octal}: incorrect omitted byte count"
            );
        }
    }
}
