use std::path::PathBuf;

use mel_audio::{AudioRenderer, PianoAudioRenderer, RenderConfig};
use mel_core::Rational;
use mel_instrument::{PerformancePrimitive, PerformanceProject, PianoPrimitive};
use mel_ir::Music;

fn source() -> String {
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../examples/ode_to_joy.mel");
    std::fs::read_to_string(path).unwrap()
}

fn bar_count(music: &Music) -> usize {
    match music {
        Music::Bar { music, .. } => 1 + bar_count(music),
        Music::Sequence(items) | Music::Parallel(items) => items.iter().map(bar_count).sum(),
        Music::Transform { music, .. } => bar_count(music),
        Music::Leaf { .. } => 0,
    }
}

#[test]
fn ode_has_three_parallel_sixty_four_beat_tracks_and_sixteen_bars_each() {
    let source = source();
    let score = mel_cli::structural_ir("ode_to_joy.mel", &source).unwrap();
    assert_eq!(score.meter.unwrap().beats(), Rational::new(4, 1).unwrap());
    assert_eq!(score.tracks.len(), 3);
    for track in &score.tracks {
        assert_eq!(
            track.music.duration(),
            Rational::new(64, 1).unwrap(),
            "{}",
            track.name
        );
        assert_eq!(bar_count(&track.music), 16, "{}", track.name);
    }
    let timeline = mel_cli::timeline("ode_to_joy.mel", &source).unwrap();
    for track in &timeline.tracks {
        assert_eq!(track.events.first().unwrap().start, Rational::ZERO);
    }
}

#[test]
fn ode_melody_opening_resolves_as_written() {
    let source = source();
    let timeline = mel_cli::timeline("ode_to_joy.mel", &source).unwrap();
    let melody: Vec<_> = timeline.tracks[0]
        .events
        .iter()
        .filter_map(|event| match event.primitive {
            PerformancePrimitive::Piano(PianoPrimitive::Tone { key, .. }) => {
                Some(key.chromatic_index())
            }
            _ => None,
        })
        .take(12)
        .collect();
    assert_eq!(melody, vec![64, 64, 65, 67, 67, 65, 64, 62, 60, 60, 62, 64]);
}

#[test]
fn ode_round_trips_through_melx_with_expected_performance() {
    let source = source();
    let package = mel_cli::executable("ode_to_joy.mel", "ode_to_joy", &source).unwrap();
    let loaded = mel_melx::MelxPackage::from_bytes(&package.to_bytes().unwrap()).unwrap();
    assert_eq!(loaded.manifest.track_count, 3);
    assert_eq!(
        loaded.manifest.logical_duration.to_rational().unwrap(),
        Rational::new(64, 1).unwrap()
    );
    let primitive_count: usize = loaded
        .performance
        .tracks
        .iter()
        .map(|track| track.primitives.len())
        .sum();
    assert_eq!(primitive_count, 149);
}

#[test]
fn ode_audio_has_three_simultaneous_track_contributions_and_exact_duration() {
    let source = source();
    let package = mel_cli::executable("ode_to_joy.mel", "ode_to_joy", &source).unwrap();
    let performance = package.to_performance().unwrap();
    assert_eq!(performance.tracks.len(), 3);
    let config = RenderConfig::default();
    let combined = PianoAudioRenderer.render(&performance, config).unwrap();
    assert_eq!(combined.frame_count(), 1_411_200);

    for track in &performance.tracks {
        let isolated = PerformanceProject {
            tempo_bpm: performance.tempo_bpm,
            tracks: vec![track.clone()],
        };
        let rendered = PianoAudioRenderer.render(&isolated, config).unwrap();
        assert_eq!(
            rendered.frame_count(),
            combined.frame_count(),
            "{}",
            track.name
        );
        assert!(
            rendered.samples.iter().any(|sample| *sample != 0.0),
            "{}",
            track.name
        );
    }
}
