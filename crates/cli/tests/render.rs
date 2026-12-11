use std::fs::File;
use std::io::{BufReader, BufWriter};
use std::process::Command;

#[test]
fn png_preserves_hidden_rgb_and_applies_exposure_to_premultiplied_pixels() {
    let folder = std::env::temp_dir().join(format!("kinejolt-cli-test-{}", std::process::id()));
    std::fs::create_dir_all(&folder).unwrap();
    let source = folder.join("source.png");
    let target = folder.join("target.png");
    let input = [10, 20, 30, 128, 7, 8, 9, 0];
    let mut encoder = png::Encoder::new(BufWriter::new(File::create(&source).unwrap()), 2, 1);
    encoder.set_color(png::ColorType::Rgba);
    encoder.set_depth(png::BitDepth::Eight);
    let mut writer = encoder.write_header().unwrap();
    writer.write_image_data(&input).unwrap();
    writer.finish().unwrap();

    for (settings, expected) in [
        (["Amount=0", "Ev=1"], input),
        (["Mode=5", "Ev=1"], [20, 40, 60, 128, 0, 0, 0, 0]),
    ] {
        let result = Command::new(env!("CARGO_BIN_EXE_kinejolt-cli"))
            .arg("render")
            .arg("--input")
            .arg(&source)
            .arg("--output")
            .arg(&target)
            .args([
                "--fps",
                "24000/1001",
                "--set",
                settings[0],
                "--set",
                settings[1],
            ])
            .output()
            .unwrap();
        assert!(
            result.status.success(),
            "{}",
            String::from_utf8_lossy(&result.stderr)
        );
        let mut reader = png::Decoder::new(BufReader::new(File::open(&target).unwrap()))
            .read_info()
            .unwrap();
        let mut output = [0; 8];
        let info = reader.next_frame(&mut output).unwrap();
        assert_eq!(
            (info.width, info.height, info.color_type),
            (2, 1, png::ColorType::Rgba)
        );
        assert_eq!(output, expected);
    }
    std::fs::remove_file(target).unwrap();
    std::fs::remove_file(source).unwrap();
    std::fs::remove_dir(folder).unwrap();
}

#[test]
fn adobe_only_motion_parameters_cannot_be_silently_ignored() {
    for argument in ["TimeOrigin=2", "1106=2", "RandomizeByIndex=0", "1107=0"] {
        let result = Command::new(env!("CARGO_BIN_EXE_kinejolt-cli"))
            .args([
                "render",
                "--pattern",
                "chart",
                "--output",
                "unused.png",
                "--set",
                argument,
            ])
            .output()
            .unwrap();
        assert!(!result.status.success());
        assert!(String::from_utf8_lossy(&result.stderr).contains("不明なパラメーター"));
    }
}
