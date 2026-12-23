use image::ImageEncoder;
use reagent::{
    render,
    tools::{self, ToolState},
};
use serde_json::json;
use std::process::Command;

#[test]
fn image_activity_reports_resize_not_orientation() {
    if let Some(root) = std::env::var_os("ORIENTATION_DISPLAY_FIXTURE") {
        let root = std::path::Path::new(&root);
        let config =
            json!({"workspace":root.to_str().unwrap(),"provider":"openai","_display":true});
        let mut tools = ToolState::new(&config).unwrap();
        for (orientation, width, height) in (1..=8)
            .map(|o| (o, 100, 60))
            .chain([(1, 2200, 1200), (6, 2200, 1200)])
        {
            let name = format!("image-{orientation}-{width}.jpg");
            let mut bytes = Vec::new();
            let mut encoder = image::codecs::jpeg::JpegEncoder::new(&mut bytes);
            let mut exif = vec![
                b'I', b'I', 42, 0, 8, 0, 0, 0, 1, 0, 0x12, 1, 3, 0, 1, 0, 0, 0, 0, 0, 0, 0, 0, 0,
                0, 0,
            ];
            exif[18] = orientation;
            encoder.set_exif_metadata(exif).unwrap();
            encoder
                .write_image(
                    &vec![120; width as usize * height as usize * 3],
                    width,
                    height,
                    image::ExtendedColorType::Rgb8,
                )
                .unwrap();
            std::fs::write(root.join(&name), bytes).unwrap();
            let args = json!({"path":name}).to_string();
            let result = tools::execute(&mut tools, &config, "view_image", &args).unwrap();
            assert_eq!(result["ok"], true, "{result}");
            let resized = width > 100;
            assert_eq!(result["data"]["preview_resized"], resized, "{result}");
            for tool in ["view_image", "generate_image"] {
                let call = json!({"name":tool,"arguments":json!({"path":name,"output_path":name}).to_string()});
                render::tool_finished(&call, &result, &config, &mut json!({}));
            }
        }
        return;
    }
    let temp = tempfile::tempdir().unwrap();
    let output = Command::new(std::env::current_exe().unwrap())
        .args([
            "--exact",
            "image_activity_reports_resize_not_orientation",
            "--nocapture",
        ])
        .env("ORIENTATION_DISPLAY_FIXTURE", temp.path())
        .env("HOME", temp.path())
        .env("XDG_CACHE_HOME", temp.path().join("cache"))
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "{}\n{}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
    let stderr = String::from_utf8(output.stderr).unwrap();
    for orientation in 1..=8 {
        for name in ["view_image", "generate_image"] {
            let line = stderr
                .lines()
                .find(|line| {
                    line.contains(name) && line.contains(&format!("image-{orientation}-100.jpg"))
                })
                .unwrap();
            assert!(!line.contains("preview resized"), "{line}");
        }
    }
    for orientation in [1, 6] {
        for name in ["view_image", "generate_image"] {
            let line = stderr
                .lines()
                .find(|line| {
                    line.contains(name) && line.contains(&format!("image-{orientation}-2200.jpg"))
                })
                .unwrap();
            assert!(line.contains("preview resized"), "{line}");
        }
    }
}
