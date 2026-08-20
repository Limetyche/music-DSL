use std::fs;
use std::path::PathBuf;
use std::process::Command;

fn temporary_directory() -> PathBuf {
    let nonce = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    std::env::temp_dir().join(format!("mel-audio-cli-{}-{nonce}", std::process::id()))
}

#[test]
fn source_and_melx_render_through_the_same_audio_pipeline() {
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    let source = fs::read_to_string(root.join("../../examples/render_test.mel")).unwrap();
    let directory = temporary_directory();
    fs::create_dir_all(&directory).unwrap();
    let input = directory.join("render_test.mel");
    fs::write(&input, source).unwrap();
    let binary = env!("CARGO_BIN_EXE_mel");

    let source_wav = directory.join("from_source.wav");
    let source_render = Command::new(binary)
        .args([
            "render",
            input.to_str().unwrap(),
            "--wav",
            source_wav.to_str().unwrap(),
        ])
        .output()
        .unwrap();
    assert!(
        source_render.status.success(),
        "{}",
        String::from_utf8_lossy(&source_render.stderr)
    );

    let build = Command::new(binary)
        .args(["build", input.to_str().unwrap()])
        .output()
        .unwrap();
    assert!(build.status.success());
    let melx_wav = directory.join("from_melx.wav");
    let melx = input.with_extension("melx");
    let melx_render = Command::new(binary)
        .args([
            "render",
            melx.to_str().unwrap(),
            "--wav",
            melx_wav.to_str().unwrap(),
        ])
        .output()
        .unwrap();
    assert!(
        melx_render.status.success(),
        "{}",
        String::from_utf8_lossy(&melx_render.stderr)
    );

    let source_bytes = fs::read(source_wav).unwrap();
    let melx_bytes = fs::read(melx_wav).unwrap();
    assert_eq!(source_bytes, melx_bytes);
    assert_eq!(&melx_bytes[0..4], b"RIFF");
    assert_eq!(&melx_bytes[8..12], b"WAVE");
    assert_eq!(melx_bytes.len(), 44 + 88_200 * 2);
}

#[test]
fn invalid_wav_outputs_are_reported_without_panicking() {
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    let input = root.join("../../examples/render_test.mel");
    let binary = env!("CARGO_BIN_EXE_mel");
    let wrong_extension = Command::new(binary)
        .args(["render", input.to_str().unwrap(), "--wav", "not-a-wave.mp3"])
        .output()
        .unwrap();
    assert!(!wrong_extension.status.success());
    assert!(String::from_utf8_lossy(&wrong_extension.stderr).contains(".wav extension"));

    let missing_parent = temporary_directory().join("missing").join("output.wav");
    let invalid_path = Command::new(binary)
        .args([
            "render",
            input.to_str().unwrap(),
            "--wav",
            missing_parent.to_str().unwrap(),
        ])
        .output()
        .unwrap();
    assert!(!invalid_path.status.success());
    assert!(!invalid_path.stderr.is_empty());
}
