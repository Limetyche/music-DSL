use std::fs;
use std::path::PathBuf;
use std::process::Command;

#[test]
fn build_inspect_and_export_work_as_products() {
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    let source = fs::read_to_string(root.join("../../examples/scale.mel")).unwrap();
    let nonce = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let directory =
        std::env::temp_dir().join(format!("mel-cli-test-{}-{nonce}", std::process::id()));
    fs::create_dir_all(&directory).unwrap();
    let input = directory.join("scale.mel");
    fs::write(&input, source).unwrap();
    let binary = env!("CARGO_BIN_EXE_mel");

    let build = Command::new(binary)
        .args(["build", input.to_str().unwrap()])
        .output()
        .unwrap();
    assert!(
        build.status.success(),
        "{}",
        String::from_utf8_lossy(&build.stderr)
    );
    let melx = directory.join("scale.melx");
    assert!(fs::metadata(&melx).unwrap().len() > 0);
    assert!(!directory.join("scale.mid").exists());

    let inspect = Command::new(binary)
        .args(["inspect", melx.to_str().unwrap()])
        .output()
        .unwrap();
    assert!(inspect.status.success());
    let inspection = String::from_utf8(inspect.stdout).unwrap();
    assert!(inspection.contains("MELX version: 1"));
    assert!(inspection.contains("Track piano"));

    let midi = directory.join("scale_from_melx.mid");
    let export = Command::new(binary)
        .args([
            "export",
            melx.to_str().unwrap(),
            "--midi",
            midi.to_str().unwrap(),
        ])
        .output()
        .unwrap();
    assert!(
        export.status.success(),
        "{}",
        String::from_utf8_lossy(&export.stderr)
    );
    let midi_bytes = fs::read(midi).unwrap();
    assert!(midi_bytes.starts_with(b"MThd"));

    let source_midi = directory.join("scale_from_source.mid");
    let source_export = Command::new(binary)
        .args([
            "export",
            input.to_str().unwrap(),
            "--midi",
            source_midi.to_str().unwrap(),
        ])
        .output()
        .unwrap();
    assert!(source_export.status.success());
    assert!(fs::read(source_midi).unwrap().starts_with(b"MThd"));
}
