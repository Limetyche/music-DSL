use mel_core::{Dynamic, Meter, Pitch, Rational, Scale};
use mel_diagnostics::Span;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum MusicalPitch {
    Absolute(Pitch),
    ScaleStep { step: usize, octave_shift: i8 },
    ScaleLabel { label: String, octave_shift: i8 },
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum MusicLeaf {
    Tone {
        pitch: MusicalPitch,
        duration: Rational,
        dynamic: Dynamic,
    },
    Rest {
        duration: Rational,
    },
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Music {
    Leaf {
        leaf: MusicLeaf,
        span: Span,
    },
    Sequence(Vec<Music>),
    Parallel(Vec<Music>),
    Bar {
        music: Box<Music>,
        expected: Rational,
        span: Span,
    },
    Transform {
        transform: MusicTransform,
        music: Box<Music>,
    },
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum MusicTransform {
    Repeat(usize),
    Transpose(i16),
    Reverse,
    Stretch(Rational),
}

impl Music {
    #[must_use]
    pub fn duration(&self) -> Rational {
        match self {
            Self::Leaf { leaf, .. } => match leaf {
                MusicLeaf::Tone { duration, .. } | MusicLeaf::Rest { duration } => *duration,
            },
            Self::Sequence(items) => items.iter().fold(Rational::ZERO, |a, m| a + m.duration()),
            Self::Parallel(items) => items
                .iter()
                .fold(Rational::ZERO, |a, m| a.max(m.duration())),
            Self::Bar { music, .. } => music.duration(),
            Self::Transform { transform, music } => match transform {
                MusicTransform::Repeat(n) => {
                    music.duration() * Rational::new(*n as i64, 1).expect("integer rational")
                }
                MusicTransform::Transpose(_) => music.duration(),
                MusicTransform::Reverse => music.duration(),
                MusicTransform::Stretch(factor) => music.duration() * *factor,
            },
        }
    }
    #[must_use]
    pub fn has_pitch_semantics(&self) -> bool {
        match self {
            Self::Leaf { leaf, .. } => matches!(leaf, MusicLeaf::Tone { .. }),
            Self::Sequence(v) | Self::Parallel(v) => v.iter().any(Self::has_pitch_semantics),
            Self::Bar { music, .. } => music.has_pitch_semantics(),
            Self::Transform { music, .. } => music.has_pitch_semantics(),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct StructuralTrack {
    pub name: String,
    pub instrument: String,
    pub scale: Option<Scale>,
    pub music: Music,
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MusicProject {
    pub tempo_bpm: u32,
    pub meter: Option<Meter>,
    pub tracks: Vec<StructuralTrack>,
}
