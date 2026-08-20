use std::path::PathBuf;

#[test]
fn melx_does_not_depend_on_cli_or_midi() {
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    let manifest = std::fs::read_to_string(root.join("Cargo.toml")).unwrap();
    assert!(!manifest.contains("mel-midi"));
    assert!(!manifest.contains("mel-audio"));
    assert!(!manifest.contains("mel-cli"));
}

#[test]
fn melx_container_does_not_embed_rendered_audio() {
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    let source = std::fs::read_to_string(root.join("../../examples/render_test.mel")).unwrap();
    let tokens = mel_lexer::lex("render_test.mel", &source).unwrap();
    let ast = mel_parser::parse("render_test.mel", tokens).unwrap();
    let score = mel_semantic::analyze("render_test.mel", &ast).unwrap();
    let performance = mel_instrument::realize_project("render_test.mel", &score).unwrap();
    let bytes = mel_melx::MelxPackage::from_compilation("render_test", &score, &performance)
        .unwrap()
        .to_bytes()
        .unwrap();
    assert!(
        bytes
            .windows(b"score.bin".len())
            .any(|item| item == b"score.bin")
    );
    assert!(
        bytes
            .windows(b"performance.bin".len())
            .any(|item| item == b"performance.bin")
    );
    assert!(!bytes.windows(b".wav".len()).any(|item| item == b".wav"));
}

#[test]
fn executable_score_schema_is_not_piano_or_midi_specific() {
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    let source = std::fs::read_to_string(root.join("src/lib.rs")).unwrap();
    let start = source.find("pub struct ExecutableScore").unwrap();
    let end = source.find("pub struct PerformanceData").unwrap();
    let score_schema = &source[start..end];
    for forbidden in ["PianoKey", "PianoPrimitive", "MidiNote", "MidiChannel"] {
        assert!(
            !score_schema.contains(forbidden),
            "score schema leaked `{forbidden}`"
        );
    }
}
