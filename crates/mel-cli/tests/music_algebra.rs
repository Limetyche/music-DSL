use mel_core::Rational;
use mel_instrument::{PerformancePrimitive, PianoPrimitive};

fn timeline(source: &str) -> mel_instrument::Timeline {
    mel_cli::timeline("algebra.mel", source).unwrap()
}

fn tone_data(source: &str) -> Vec<(Rational, u8, Rational)> {
    timeline(source).tracks[0]
        .events
        .iter()
        .filter_map(|event| match event.primitive {
            PerformancePrimitive::Piano(PianoPrimitive::Tone { key, duration, .. }) => {
                Some((event.start, key.chromatic_index(), duration))
            }
            _ => None,
        })
        .collect()
}

#[test]
fn patterns_are_composable_music_values() {
    let source = "scale C major\ninstrument Piano\npattern A { do re }\npattern B = A\npattern C { A B mi }\nplay C\n";
    let tones = tone_data(source);
    let pitches: Vec<_> = tones.iter().map(|item| item.1).collect();
    assert_eq!(pitches, vec![60, 62, 60, 62, 64]);
}

#[test]
fn interval_is_a_domain_value_and_errors_are_typed() {
    let named = "scale C major\ninstrument Piano\ninterval fifth = P5\npattern A { do }\nplay A |> transpose(fifth)\n";
    assert_eq!(tone_data(named)[0].1, 67);

    let undefined = mel_cli::structural_ir(
        "undefined.mel",
        "scale C major\ninstrument Piano\npattern A { do }\nplay A |> transpose(missing)\n",
    )
    .unwrap_err();
    assert!(
        undefined
            .iter()
            .any(|error| error.message.contains("undefined interval"))
    );

    let wrong_domain = mel_cli::structural_ir(
        "domain.mel",
        "interval fifth = P5\ninstrument Piano\nplay fifth\n",
    )
    .unwrap_err();
    assert!(
        wrong_domain
            .iter()
            .any(|error| error.message.contains("cannot be used as Music"))
    );
}

#[test]
fn repeat_block_and_operator_share_sequence_semantics() {
    let operator = timeline("instrument Piano\npattern A { C4:1/2 }\nplay A * 4\n");
    let block = timeline("instrument Piano\nrepeat 4 { C4:1/2 }\n");
    assert_eq!(operator, block);
    assert_eq!(
        operator.tracks[0].events.last().unwrap().start,
        Rational::new(3, 2).unwrap()
    );

    for multiplier in ["0", "-1"] {
        let source = format!("instrument Piano\npattern A {{ C4 }}\nplay A * {multiplier}\n");
        let errors = mel_cli::structural_ir("repeat.mel", &source).unwrap_err();
        assert!(
            errors
                .iter()
                .any(|error| error.message.contains("repeat multiplier must be positive"))
        );
    }
}

#[test]
fn reverse_and_parallel_reverse_are_structural() {
    let reversed =
        tone_data("scale C major\ninstrument Piano\npattern A { do re mi }\nplay A |> reverse\n");
    assert_eq!(
        reversed.iter().map(|item| item.1).collect::<Vec<_>>(),
        vec![64, 62, 60]
    );

    let parallel = tone_data("scale C major\ninstrument Piano\nplay { [do re] so } |> reverse\n");
    assert_eq!(parallel[0], (Rational::ZERO, 67, Rational::ONE));
    assert_eq!(parallel[1].0, Rational::ONE);
    assert_eq!(parallel[2].0, Rational::ONE);
}

#[test]
fn stretch_and_pipeline_are_exact_and_left_to_right() {
    let source = "scale C major\ninstrument Piano\ninterval fifth = P5\npattern A { do re }\nplay A |> transpose(fifth) |> reverse |> stretch(1/2)\n";
    let tones = tone_data(source);
    assert_eq!(
        tones,
        vec![
            (Rational::ZERO, 69, Rational::new(1, 2).unwrap()),
            (
                Rational::new(1, 2).unwrap(),
                67,
                Rational::new(1, 2).unwrap()
            )
        ]
    );

    for factor in ["0", "-1"] {
        let source = format!("instrument Piano\nplay C4 |> stretch({factor})\n");
        let errors = mel_cli::structural_ir("stretch.mel", &source).unwrap_err();
        assert!(
            errors
                .iter()
                .any(|error| error.message.contains("stretch factor must be positive"))
        );
    }
}

#[test]
fn post_transform_meter_validation_rejects_changed_assertions() {
    let source = "meter 4/4\nscale C major\ninstrument Piano\npattern A { | do re mi fa | }\nplay A |> stretch(1/2)\n";
    let errors = mel_cli::structural_ir("meter.mel", source).unwrap_err();
    assert!(
        errors
            .iter()
            .any(|error| error.message.contains("after transforms"))
    );
}

#[test]
fn melx_contains_only_canonical_music_and_bound_performance() {
    let source = std::fs::read_to_string(
        std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("../../examples/music_algebra.mel"),
    )
    .unwrap();
    let package = mel_cli::executable("music_algebra.mel", "music_algebra", &source).unwrap();
    assert_eq!(
        package.performance.source_score_fingerprint,
        package.score_fingerprint().unwrap()
    );
    let debug = format!("{:?}", package.score);
    for source_operation in ["PatternRef", "Repeat", "Transpose", "Reverse", "Stretch"] {
        assert!(
            !debug.contains(source_operation),
            "unlowered {source_operation}"
        );
    }
    let loaded = mel_melx::MelxPackage::from_bytes(&package.to_bytes().unwrap()).unwrap();
    assert_eq!(loaded, package);
}
