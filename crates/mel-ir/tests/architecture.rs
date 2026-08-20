use mel_core::{Dynamic, Pitch, Rational};
use mel_ir::{MusicLeaf, MusicalPitch};
use std::path::PathBuf;

#[test]
fn structural_ir_has_no_instrument_or_backend_dependency() {
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    let manifest = std::fs::read_to_string(root.join("Cargo.toml")).unwrap();
    let source = std::fs::read_to_string(root.join("src/lib.rs")).unwrap();
    for forbidden in [
        "mel-instrument",
        "mel-midi",
        "PianoKey",
        "MidiNoteOn",
        "MidiChannel",
    ] {
        assert!(
            !manifest.contains(forbidden) && !source.contains(forbidden),
            "Music IR leaked `{forbidden}`"
        );
    }
}

#[test]
fn relative_absolute_and_primitive_concepts_are_distinct() {
    let relative = MusicalPitch::ScaleStep {
        step: 1,
        octave_shift: 0,
    };
    let absolute = MusicalPitch::Absolute(Pitch::parse("C4").unwrap());
    assert_ne!(relative, absolute);
    let leaf = MusicLeaf::Tone {
        pitch: relative,
        duration: Rational::ONE,
        dynamic: Dynamic::Mf,
    };
    assert!(matches!(leaf, MusicLeaf::Tone { .. }));
}
