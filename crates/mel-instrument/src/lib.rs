use mel_core::{Dynamic, Pitch, Rational, Scale};
use mel_diagnostics::{Diagnostic, Span};
use mel_ir::{Music, MusicLeaf, MusicProject, MusicTransform, MusicalPitch, StructuralTrack};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PianoKey(pub u8);

impl PianoKey {
    pub fn from_pitch(pitch: Pitch) -> Result<Self, String> {
        if pitch.cents_offset != 0 {
            return Err("Piano cannot realize a microtonal pitch".into());
        }
        if !(21..=108).contains(&pitch.chromatic_index) {
            return Err(format!(
                "pitch is outside the 88-key Piano range: chromatic index {}",
                pitch.chromatic_index
            ));
        }
        Ok(Self((pitch.chromatic_index - 20) as u8))
    }
    #[must_use]
    pub const fn chromatic_index(self) -> u8 {
        self.0 + 20
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PianoPrimitive {
    Tone {
        key: PianoKey,
        duration: Rational,
        velocity: u8,
    },
    PedalDown,
    PedalUp,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PerformancePrimitive {
    Piano(PianoPrimitive),
    Silence { duration: Rational },
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PerformanceMusic {
    Primitive(PerformancePrimitive),
    Sequence(Vec<PerformanceMusic>),
    Parallel(Vec<PerformanceMusic>),
}

impl PerformanceMusic {
    #[must_use]
    pub fn duration(&self) -> Rational {
        match self {
            Self::Primitive(
                PerformancePrimitive::Piano(PianoPrimitive::Tone { duration, .. })
                | PerformancePrimitive::Silence { duration },
            ) => *duration,
            Self::Primitive(PerformancePrimitive::Piano(
                PianoPrimitive::PedalDown | PianoPrimitive::PedalUp,
            )) => Rational::ZERO,
            Self::Sequence(v) => v.iter().fold(Rational::ZERO, |a, m| a + m.duration()),
            Self::Parallel(v) => v.iter().fold(Rational::ZERO, |a, m| a.max(m.duration())),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PerformanceTrack {
    pub name: String,
    pub instrument: String,
    pub music: PerformanceMusic,
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PerformanceProject {
    pub tempo_bpm: u32,
    pub tracks: Vec<PerformanceTrack>,
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ScheduledPrimitive {
    pub start: Rational,
    pub primitive: PerformancePrimitive,
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TimelineTrack {
    pub name: String,
    pub events: Vec<ScheduledPrimitive>,
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Timeline {
    pub tempo_bpm: u32,
    pub tracks: Vec<TimelineTrack>,
}

/// A realizer receives an entire structural track, leaving room for phrase-level
/// fingering, voicing, or gesture decisions in future instruments.
pub trait InstrumentRealizer {
    fn realize_region(
        &self,
        file: &str,
        region: &StructuralTrack,
    ) -> Result<PerformanceTrack, Vec<Diagnostic>>;
}

#[derive(Default)]
pub struct PianoRealizer;

impl InstrumentRealizer for PianoRealizer {
    fn realize_region(
        &self,
        file: &str,
        region: &StructuralTrack,
    ) -> Result<PerformanceTrack, Vec<Diagnostic>> {
        let mut errors = Vec::new();
        let music = self.realize_music(file, &region.music, region.scale.as_ref(), 0, &mut errors);
        if errors.is_empty() {
            Ok(PerformanceTrack {
                name: region.name.clone(),
                instrument: region.instrument.clone(),
                music: music.expect("music exists without errors"),
            })
        } else {
            Err(errors)
        }
    }
}

impl PianoRealizer {
    fn realize_music(
        &self,
        file: &str,
        music: &Music,
        scale: Option<&Scale>,
        transpose: i16,
        errors: &mut Vec<Diagnostic>,
    ) -> Option<PerformanceMusic> {
        match music {
            Music::Leaf {
                leaf: MusicLeaf::Rest { duration },
                ..
            } => Some(PerformanceMusic::Primitive(PerformancePrimitive::Silence {
                duration: *duration,
            })),
            Music::Leaf {
                leaf:
                    MusicLeaf::Tone {
                        pitch,
                        duration,
                        dynamic,
                    },
                span,
            } => {
                let mut pitch = resolve_pitch(pitch, scale)
                    .map_err(|e| errors.push(Diagnostic::new(file, *span, e)))
                    .ok()?;
                pitch.chromatic_index += transpose;
                let key = PianoKey::from_pitch(pitch)
                    .map_err(|e| errors.push(Diagnostic::new(file, *span, e)))
                    .ok()?;
                Some(PerformanceMusic::Primitive(PerformancePrimitive::Piano(
                    PianoPrimitive::Tone {
                        key,
                        duration: *duration,
                        velocity: piano_velocity(*dynamic),
                    },
                )))
            }
            Music::Sequence(v) => self
                .realize_many(file, v, scale, transpose, errors)
                .map(PerformanceMusic::Sequence),
            Music::Parallel(v) => self
                .realize_many(file, v, scale, transpose, errors)
                .map(PerformanceMusic::Parallel),
            Music::Bar { music, .. } => self.realize_music(file, music, scale, transpose, errors),
            Music::Transform {
                transform: MusicTransform::Repeat(times),
                music,
            } => {
                let body = self.realize_music(file, music, scale, transpose, errors)?;
                Some(PerformanceMusic::Sequence(
                    (0..*times).map(|_| body.clone()).collect(),
                ))
            }
            Music::Transform {
                transform: MusicTransform::Transpose(semitones),
                music,
            } => self.realize_music(file, music, scale, transpose + semitones, errors),
            Music::Transform {
                transform: MusicTransform::Reverse,
                music,
            } => self.realize_music(file, music, scale, transpose, errors),
            Music::Transform {
                transform: MusicTransform::Stretch(_),
                music,
            } => self.realize_music(file, music, scale, transpose, errors),
        }
    }
    fn realize_many(
        &self,
        file: &str,
        music: &[Music],
        scale: Option<&Scale>,
        transpose: i16,
        errors: &mut Vec<Diagnostic>,
    ) -> Option<Vec<PerformanceMusic>> {
        let mut result = Vec::new();
        for m in music {
            if let Some(p) = self.realize_music(file, m, scale, transpose, errors) {
                result.push(p);
            }
        }
        if errors.is_empty() {
            Some(result)
        } else {
            None
        }
    }
}

const fn piano_velocity(dynamic: Dynamic) -> u8 {
    match dynamic {
        Dynamic::Pp => 32,
        Dynamic::P => 48,
        Dynamic::Mp => 64,
        Dynamic::Mf => 80,
        Dynamic::F => 100,
        Dynamic::Ff => 116,
    }
}

fn resolve_pitch(pitch: &MusicalPitch, scale: Option<&Scale>) -> Result<Pitch, String> {
    match pitch {
        MusicalPitch::Absolute(p) => Ok(*p),
        MusicalPitch::ScaleStep { step, octave_shift } => scale
            .ok_or_else(|| "relative pitch requires a scale context".to_string())?
            .resolve_step(*step, *octave_shift),
        MusicalPitch::ScaleLabel {
            label,
            octave_shift,
        } => {
            let scale = scale.ok_or_else(|| "scale label requires a scale context".to_string())?;
            let step = scale.step_for_label(label)?;
            scale.resolve_step(step, *octave_shift)
        }
    }
}

pub fn realize_project(
    file: &str,
    project: &MusicProject,
) -> Result<PerformanceProject, Vec<Diagnostic>> {
    let piano = PianoRealizer;
    let mut tracks = Vec::new();
    let mut errors = Vec::new();
    for region in &project.tracks {
        if region.instrument.eq_ignore_ascii_case("Piano") {
            match piano.realize_region(file, region) {
                Ok(t) => tracks.push(t),
                Err(mut e) => errors.append(&mut e),
            }
        } else {
            errors.push(Diagnostic::new(
                file,
                Span::default(),
                format!("unknown or unsupported instrument `{}`", region.instrument),
            ));
        }
    }
    if errors.is_empty() {
        Ok(PerformanceProject {
            tempo_bpm: project.tempo_bpm,
            tracks,
        })
    } else {
        Err(errors)
    }
}

#[must_use]
pub fn lower_timeline(project: &PerformanceProject) -> Timeline {
    let tracks = project
        .tracks
        .iter()
        .map(|track| {
            let mut events = Vec::new();
            flatten(&track.music, Rational::ZERO, &mut events);
            TimelineTrack {
                name: track.name.clone(),
                events,
            }
        })
        .collect();
    Timeline {
        tempo_bpm: project.tempo_bpm,
        tracks,
    }
}

fn flatten(music: &PerformanceMusic, start: Rational, events: &mut Vec<ScheduledPrimitive>) {
    match music {
        PerformanceMusic::Primitive(p) => events.push(ScheduledPrimitive {
            start,
            primitive: p.clone(),
        }),
        PerformanceMusic::Sequence(v) => {
            let mut cursor = start;
            for m in v {
                flatten(m, cursor, events);
                cursor = cursor + m.duration();
            }
        }
        PerformanceMusic::Parallel(v) => {
            for m in v {
                flatten(m, start, events)
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use mel_ir::{MusicLeaf, MusicalPitch};
    fn leaf(step: usize) -> Music {
        Music::Leaf {
            leaf: MusicLeaf::Tone {
                pitch: MusicalPitch::ScaleStep {
                    step,
                    octave_shift: 0,
                },
                duration: Rational::ONE,
                dynamic: Dynamic::Mf,
            },
            span: Span::default(),
        }
    }
    #[test]
    fn sequence_parallel_and_mixed_timing() {
        let perf = PerformanceProject {
            tempo_bpm: 120,
            tracks: vec![PerformanceTrack {
                name: "x".into(),
                instrument: "Piano".into(),
                music: PerformanceMusic::Sequence(vec![
                    tone(1),
                    PerformanceMusic::Parallel(vec![tone(2), tone(3)]),
                    tone(4),
                ]),
            }],
        };
        let timeline = lower_timeline(&perf);
        let starts: Vec<_> = timeline.tracks[0].events.iter().map(|e| e.start).collect();
        assert_eq!(
            starts,
            vec![
                Rational::ZERO,
                Rational::ONE,
                Rational::ONE,
                Rational::new(2, 1).unwrap()
            ]
        );
    }
    #[test]
    fn piano_realization_is_separate_and_region_based() {
        let region = StructuralTrack {
            name: "x".into(),
            instrument: "Piano".into(),
            scale: Some(Scale::new("C", mel_core::ScaleKind::Major).unwrap()),
            music: Music::Sequence(vec![leaf(1), leaf(3)]),
        };
        let output = PianoRealizer.realize_region("x", &region).unwrap();
        assert!(matches!(output.music, PerformanceMusic::Sequence(_)));
    }
    fn tone(key: u8) -> PerformanceMusic {
        PerformanceMusic::Primitive(PerformancePrimitive::Piano(PianoPrimitive::Tone {
            key: PianoKey(key),
            duration: Rational::ONE,
            velocity: 80,
        }))
    }
}
