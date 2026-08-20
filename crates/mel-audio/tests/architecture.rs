use std::path::PathBuf;

#[test]
fn audio_backend_depends_on_performance_but_not_midi_or_compiler_layers() {
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    let manifest = std::fs::read_to_string(root.join("Cargo.toml")).unwrap();
    assert!(manifest.contains("mel-instrument"));
    for forbidden in [
        "mel-midi",
        "mel-melx",
        "mel-parser",
        "mel-semantic",
        "mel-cli",
    ] {
        assert!(
            !manifest.contains(forbidden),
            "audio depends on `{forbidden}`"
        );
    }
}

#[test]
fn renderer_api_accepts_the_complete_performance_context() {
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    let source = std::fs::read_to_string(root.join("src/lib.rs")).unwrap();
    let start = source.find("pub trait AudioRenderer").unwrap();
    let end = source.find("pub struct PianoAudioRenderer").unwrap();
    let api = &source[start..end];
    assert!(api.contains("PerformanceProject"));
    assert!(!api.contains("MusicProject"));
    assert!(!api.contains("Program"));
}
