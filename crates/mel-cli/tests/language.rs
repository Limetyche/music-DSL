fn errors(source: &str) -> Vec<String> {
    mel_cli::structural_ir("test.mel", source)
        .unwrap_err()
        .into_iter()
        .map(|d| d.message)
        .collect()
}

#[test]
fn required_diagnostics_are_reported() {
    let cases = [
        ("@", "invalid token"),
        ("instrument Piano\nCz4\n", "invalid pitch"),
        ("instrument Piano\nC4:1/0\n", "denominator cannot be zero"),
        (
            "instrument Piano\nC4:0\n",
            "duration must be greater than zero",
        ),
        ("tempo 0\n", "tempo must be positive"),
        ("meter 0/4\n", "invalid meter"),
        ("scale C mystery\n", "unknown scale"),
        (
            "scale C pentatonic\ninstrument Piano\n6\n",
            "invalid scale step",
        ),
        ("instrument Piano\nplay missing\n", "undefined pattern"),
        ("pattern a { C4 }\npattern a { C4 }\n", "duplicate pattern"),
        (
            "meter 4/4\ninstrument Piano\n| C4 C4 C4 |\n",
            "bar requires 4 beats",
        ),
        (
            "pattern a { C4 }\nplay a\n",
            "play without resolvable instrument",
        ),
        (
            "instrument Piano\n{ C4 } |> invert(1)\n",
            "unsupported transform",
        ),
    ];
    for (source, expected) in cases {
        let messages = errors(source);
        assert!(
            messages.iter().any(|message| message.contains(expected)),
            "missing `{expected}` in {messages:?}"
        );
    }
}

#[test]
fn transpose_dynamics_octaves_rests_and_exact_thirds_work() {
    let source = "tempo 120\nmeter 2/4\nscale C major\ninstrument Piano\ndynamics ff\n| { do:1/3 do:1/3 do:1/3 } |> transpose(P5) _:1 |\n";
    let timeline = mel_cli::timeline("test.mel", source).unwrap();
    let events = &timeline.tracks[0].events;
    let tones: Vec<_> =
        events
            .iter()
            .filter_map(|event| match &event.primitive {
                mel_instrument::PerformancePrimitive::Piano(
                    mel_instrument::PianoPrimitive::Tone { key, velocity, .. },
                ) => Some((event.start, key.chromatic_index(), *velocity)),
                _ => None,
            })
            .collect();
    assert_eq!(tones[0].1, 67);
    assert_eq!(tones[0].2, 116);
    assert_eq!(tones[2].0, mel_core::Rational::new(2, 3).unwrap());
    assert!(matches!(
        events.last().unwrap().primitive,
        mel_instrument::PerformancePrimitive::Silence { .. }
    ));

    let octave = mel_cli::timeline(
        "octave.mel",
        "scale C major\ninstrument Piano\ndo, do do'\n",
    )
    .unwrap();
    let keys: Vec<_> = octave.tracks[0]
        .events
        .iter()
        .filter_map(|event| match event.primitive {
            mel_instrument::PerformancePrimitive::Piano(mel_instrument::PianoPrimitive::Tone {
                key,
                ..
            }) => Some(key.chromatic_index()),
            _ => None,
        })
        .collect();
    assert_eq!(keys, vec![48, 60, 72]);
}

#[test]
fn absolute_pitch_does_not_require_scale() {
    assert!(mel_cli::timeline("absolute.mel", "instrument Piano\nC4 D4 E4\n").is_ok());
}

#[test]
fn underscore_is_rest_and_star_repeats_music() {
    assert!(mel_cli::timeline("rest.mel", "instrument Piano\n_:2\n").is_ok());
    let repeated = mel_cli::timeline(
        "repeat.mel",
        "instrument Piano\npattern tone { C4 }\nplay tone * 2\n",
    )
    .unwrap();
    assert_eq!(repeated.tracks[0].events.len(), 2);
}
