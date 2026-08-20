use std::path::PathBuf;

fn example(name: &str) -> String {
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../examples")
        .join(name);
    std::fs::read_to_string(path).unwrap()
}

#[test]
fn all_required_examples_compile_to_midi() {
    for name in [
        "scale.mel",
        "major_minor.mel",
        "pentatonic.mel",
        "chord.mel",
        "tracks.mel",
        "pattern.mel",
        "music_algebra.mel",
        "ode_to_joy.mel",
        "render_test.mel",
    ] {
        let source = example(name);
        let timeline = mel_cli::timeline(name, &source).unwrap_or_else(|e| panic!("{name}: {e:?}"));
        let bytes = mel_midi::encode(&timeline).unwrap();
        assert!(bytes.starts_with(b"MThd"));
        assert!(bytes.len() > 30);
    }
}

#[test]
fn melx_midi_export_is_a_semantic_regression_match() {
    let source = example("scale.mel");
    let direct = mel_midi::encode(&mel_cli::timeline("scale.mel", &source).unwrap()).unwrap();
    let package = mel_cli::executable("scale.mel", "scale", &source).unwrap();
    let through_melx = mel_midi::encode(&package.to_timeline().unwrap()).unwrap();
    assert_eq!(through_melx, direct);
}

#[test]
fn tracks_begin_at_zero() {
    let timeline = mel_cli::timeline("tracks.mel", &example("tracks.mel")).unwrap();
    assert_eq!(timeline.tracks.len(), 2);
    for track in timeline.tracks {
        assert_eq!(
            track.events.first().unwrap().start,
            mel_core::Rational::ZERO
        );
    }
}

#[test]
fn pattern_plays_sequentially() {
    let timeline = mel_cli::timeline("pattern.mel", &example("pattern.mel")).unwrap();
    let starts: Vec<_> = timeline.tracks[0]
        .events
        .iter()
        .filter_map(|e| match e.primitive {
            mel_instrument::PerformancePrimitive::Piano(mel_instrument::PianoPrimitive::Tone {
                ..
            }) => Some(e.start),
            _ => None,
        })
        .collect();
    assert_eq!(starts[4], mel_core::Rational::new(4, 1).unwrap());
}
