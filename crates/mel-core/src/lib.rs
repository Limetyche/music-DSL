use std::cmp::Ordering;
use std::fmt;
use std::ops::{Add, Mul};

pub const DEFAULT_TEMPO_BPM: u32 = 120;
pub const DEFAULT_VELOCITY: u8 = 80;
pub const DEFAULT_RELATIVE_OCTAVE: i8 = 4;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum IntervalKind {
    Semitone,
    Tone,
    MinorSecond,
    MajorSecond,
    MinorThird,
    MajorThird,
    PerfectFourth,
    PerfectFifth,
    MinorSixth,
    MajorSixth,
    MinorSeventh,
    MajorSeventh,
    PerfectOctave,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Interval {
    pub kind: IntervalKind,
    pub semitones: i16,
}

impl Interval {
    pub fn parse(text: &str) -> Result<Self, String> {
        let (kind, semitones) = match text {
            "semi" => (IntervalKind::Semitone, 1),
            "tone" => (IntervalKind::Tone, 2),
            "m2" => (IntervalKind::MinorSecond, 1),
            "M2" => (IntervalKind::MajorSecond, 2),
            "m3" => (IntervalKind::MinorThird, 3),
            "M3" => (IntervalKind::MajorThird, 4),
            "P4" => (IntervalKind::PerfectFourth, 5),
            "P5" => (IntervalKind::PerfectFifth, 7),
            "m6" => (IntervalKind::MinorSixth, 8),
            "M6" => (IntervalKind::MajorSixth, 9),
            "m7" => (IntervalKind::MinorSeventh, 10),
            "M7" => (IntervalKind::MajorSeventh, 11),
            "P8" => (IntervalKind::PerfectOctave, 12),
            _ => return Err(format!("invalid interval `{text}`")),
        };
        Ok(Self { kind, semitones })
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Meter {
    pub numerator: u32,
    pub denominator: u32,
}

impl Meter {
    pub fn new(numerator: u32, denominator: u32) -> Result<Self, String> {
        if numerator == 0 || denominator == 0 {
            return Err("invalid meter; both values must be positive".into());
        }
        Ok(Self {
            numerator,
            denominator,
        })
    }

    #[must_use]
    pub fn beats(self) -> Rational {
        Rational::new(i64::from(self.numerator) * 4, i64::from(self.denominator))
            .expect("positive meter denominator")
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Dynamic {
    Pp,
    P,
    Mp,
    #[default]
    Mf,
    F,
    Ff,
}

impl Dynamic {
    pub fn parse(text: &str) -> Result<Self, String> {
        match text {
            "pp" => Ok(Self::Pp),
            "p" => Ok(Self::P),
            "mp" => Ok(Self::Mp),
            "mf" => Ok(Self::Mf),
            "f" => Ok(Self::F),
            "ff" => Ok(Self::Ff),
            _ => Err(format!("invalid dynamic `{text}`")),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Rational {
    num: i64,
    den: i64,
}

impl Rational {
    pub const ZERO: Self = Self { num: 0, den: 1 };
    pub const ONE: Self = Self { num: 1, den: 1 };

    pub fn new(num: i64, den: i64) -> Result<Self, String> {
        if den == 0 {
            return Err("rational denominator cannot be zero".into());
        }
        let sign = if den < 0 { -1 } else { 1 };
        let gcd = gcd(num.unsigned_abs(), den.unsigned_abs()) as i64;
        Ok(Self {
            num: sign * num / gcd,
            den: sign * den / gcd,
        })
    }

    pub fn parse(text: &str) -> Result<Self, String> {
        if let Some((a, b)) = text.split_once('/') {
            let num = a
                .parse::<i64>()
                .map_err(|_| format!("invalid duration `{text}`"))?;
            let den = b
                .parse::<i64>()
                .map_err(|_| format!("invalid duration `{text}`"))?;
            Self::new(num, den)
        } else {
            let num = text
                .parse::<i64>()
                .map_err(|_| format!("invalid duration `{text}`"))?;
            Self::new(num, 1)
        }
    }

    #[must_use]
    pub const fn numerator(self) -> i64 {
        self.num
    }
    #[must_use]
    pub const fn denominator(self) -> i64 {
        self.den
    }
    #[must_use]
    pub const fn is_positive(self) -> bool {
        self.num > 0
    }
    #[must_use]
    pub fn max(self, other: Self) -> Self {
        if self >= other { self } else { other }
    }
}

const fn gcd(mut a: u64, mut b: u64) -> u64 {
    if a == 0 && b == 0 {
        return 1;
    }
    while b != 0 {
        let r = a % b;
        a = b;
        b = r;
    }
    if a == 0 { 1 } else { a }
}

impl Add for Rational {
    type Output = Self;
    fn add(self, rhs: Self) -> Self {
        Self::new(self.num * rhs.den + rhs.num * self.den, self.den * rhs.den)
            .expect("nonzero denominators")
    }
}
impl Mul for Rational {
    type Output = Self;
    fn mul(self, rhs: Self) -> Self {
        Self::new(self.num * rhs.num, self.den * rhs.den).expect("nonzero denominators")
    }
}
impl Ord for Rational {
    fn cmp(&self, other: &Self) -> Ordering {
        (self.num * other.den).cmp(&(other.num * self.den))
    }
}
impl PartialOrd for Rational {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}
impl fmt::Display for Rational {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        if self.den == 1 {
            write!(f, "{}", self.num)
        } else {
            write!(f, "{}/{}", self.num, self.den)
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Pitch {
    /// Chromatic semitone index where C-1 is zero. This is tuning-neutral musical data.
    pub chromatic_index: i16,
    /// Offset retained for future microtonal tunings. Milestone 1 emits zero.
    pub cents_offset: i16,
}

impl Pitch {
    pub fn parse(text: &str) -> Result<Self, String> {
        let bytes = text.as_bytes();
        if bytes.len() < 2 {
            return Err(format!("invalid pitch `{text}`"));
        }
        let base = match bytes[0].to_ascii_uppercase() {
            b'C' => 0,
            b'D' => 2,
            b'E' => 4,
            b'F' => 5,
            b'G' => 7,
            b'A' => 9,
            b'B' => 11,
            _ => return Err(format!("invalid pitch `{text}`")),
        };
        let mut index = 1;
        let accidental = match bytes.get(index) {
            Some(b'#') => {
                index += 1;
                1
            }
            Some(b'b') => {
                index += 1;
                -1
            }
            _ => 0,
        };
        let octave = text[index..]
            .parse::<i16>()
            .map_err(|_| format!("invalid pitch `{text}`"))?;
        Ok(Self {
            chromatic_index: (octave + 1) * 12 + base + accidental,
            cents_offset: 0,
        })
    }

    #[must_use]
    pub const fn from_pitch_class(pitch_class: i16, octave: i8) -> Self {
        Self {
            chromatic_index: (octave as i16 + 1) * 12 + pitch_class,
            cents_offset: 0,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ScaleKind {
    Major,
    Minor,
    Pentatonic,
    Chromatic,
    WholeTone,
}

impl ScaleKind {
    pub fn parse(text: &str) -> Result<Self, String> {
        match text {
            "major" => Ok(Self::Major),
            "minor" => Ok(Self::Minor),
            "pentatonic" => Ok(Self::Pentatonic),
            "chromatic" => Ok(Self::Chromatic),
            "whole_tone" => Ok(Self::WholeTone),
            _ => Err(format!("unknown scale `{text}`")),
        }
    }
    #[must_use]
    pub fn intervals(self) -> &'static [i16] {
        match self {
            Self::Major => &[0, 2, 4, 5, 7, 9, 11],
            Self::Minor => &[0, 2, 3, 5, 7, 8, 10],
            Self::Pentatonic => &[0, 2, 4, 7, 9],
            Self::Chromatic => &[0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11],
            Self::WholeTone => &[0, 2, 4, 6, 8, 10],
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Scale {
    pub root_pitch_class: i16,
    pub root_name: String,
    pub kind: ScaleKind,
    intervals: Vec<i16>,
}

impl Scale {
    pub fn new(root: &str, kind: ScaleKind) -> Result<Self, String> {
        let root_pitch_class = parse_pitch_class(root)?;
        Ok(Self {
            root_pitch_class,
            root_name: root.into(),
            kind,
            intervals: kind.intervals().to_vec(),
        })
    }
    #[must_use]
    pub fn len(&self) -> usize {
        self.intervals.len()
    }
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.intervals.is_empty()
    }
    pub fn resolve_step(&self, step: usize, octave_shift: i8) -> Result<Pitch, String> {
        let interval = self
            .intervals
            .get(
                step.checked_sub(1)
                    .ok_or_else(|| "scale steps start at 1".to_string())?,
            )
            .ok_or_else(|| format!("invalid scale step {step} for {}-note scale", self.len()))?;
        Ok(Pitch::from_pitch_class(
            self.root_pitch_class + interval,
            DEFAULT_RELATIVE_OCTAVE + octave_shift,
        ))
    }
    pub fn step_for_label(&self, label: &str) -> Result<usize, String> {
        let labels = self.labels();
        labels
            .iter()
            .position(|candidate| *candidate == label)
            .map(|i| i + 1)
            .ok_or_else(|| {
                format!(
                    "scale label `{label}` is not present in {} {}",
                    self.root_name,
                    format_args!("{:?}", self.kind).to_string().to_lowercase()
                )
            })
    }

    pub fn label_for_step(&self, step: usize) -> Result<&'static str, String> {
        self.labels()
            .get(step.checked_sub(1).ok_or("scale steps start at 1")?)
            .copied()
            .ok_or_else(|| format!("invalid scale step {step} for {}-note scale", self.len()))
    }

    pub fn canonical_relative(&self, pitch: Pitch) -> Option<(usize, i8, &'static str)> {
        if pitch.cents_offset != 0 {
            return None;
        }
        for step in 1..=self.len() {
            let base = self.resolve_step(step, 0).ok()?;
            let difference = pitch.chromatic_index - base.chromatic_index;
            if difference % 12 == 0
                && let Ok(octave_shift) = i8::try_from(difference / 12)
            {
                return Some((step, octave_shift, self.label_for_step(step).ok()?));
            }
        }
        None
    }

    fn labels(&self) -> &'static [&'static str] {
        match self.kind {
            ScaleKind::Major | ScaleKind::Minor => &["do", "re", "mi", "fa", "so", "la", "si"],
            ScaleKind::Pentatonic => &["do", "re", "mi", "so", "la"],
            ScaleKind::Chromatic => &[
                "do", "di", "re", "me", "mi", "fa", "fi", "so", "le", "la", "te", "si",
            ],
            ScaleKind::WholeTone => &["do", "re", "mi", "fi", "le", "te"],
        }
    }
}

fn parse_pitch_class(text: &str) -> Result<i16, String> {
    let mut chars = text.chars();
    let base: i16 = match chars.next().map(|c| c.to_ascii_uppercase()) {
        Some('C') => 0,
        Some('D') => 2,
        Some('E') => 4,
        Some('F') => 5,
        Some('G') => 7,
        Some('A') => 9,
        Some('B') => 11,
        _ => return Err(format!("invalid scale root `{text}`")),
    };
    let accidental = match chars.next() {
        None => 0,
        Some('#') => 1,
        Some('b') => -1,
        _ => return Err(format!("invalid scale root `{text}`")),
    };
    Ok((base + accidental).rem_euclid(12))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn rational_exactness() {
        assert_eq!(Rational::new(2, 4).unwrap(), Rational::new(1, 2).unwrap());
        assert_eq!(
            Rational::new(1, 3).unwrap() * Rational::new(3, 1).unwrap(),
            Rational::ONE
        );
        assert!(Rational::new(1, 2).unwrap() < Rational::new(2, 3).unwrap());
    }
    #[test]
    fn pitch_enharmonics_and_octave() {
        assert_eq!(Pitch::parse("C#4").unwrap(), Pitch::parse("Db4").unwrap());
        assert_eq!(Pitch::parse("C4").unwrap().chromatic_index, 60);
        assert_eq!(Pitch::parse("C5").unwrap().chromatic_index, 72);
    }
    #[test]
    fn scales_have_variable_cardinality() {
        let p = Scale::new("D", ScaleKind::Pentatonic).unwrap();
        assert_eq!(p.len(), 5);
        assert_eq!(p.resolve_step(4, 0).unwrap().chromatic_index, 69);
        assert_eq!(p.step_for_label("so").unwrap(), 4);
    }
    #[test]
    fn major_and_minor() {
        let d = Scale::new("D", ScaleKind::Major).unwrap();
        assert_eq!(d.resolve_step(3, 0).unwrap(), Pitch::parse("F#4").unwrap());
        let a = Scale::new("A", ScaleKind::Minor).unwrap();
        assert_eq!(a.resolve_step(3, 0).unwrap(), Pitch::parse("C5").unwrap());
    }
    #[test]
    fn interval_domain_literals_are_typed() {
        for (literal, semitones) in [
            ("semi", 1),
            ("tone", 2),
            ("m2", 1),
            ("M2", 2),
            ("m3", 3),
            ("M3", 4),
            ("P4", 5),
            ("P5", 7),
            ("m6", 8),
            ("M6", 9),
            ("m7", 10),
            ("M7", 11),
            ("P8", 12),
        ] {
            assert_eq!(Interval::parse(literal).unwrap().semitones, semitones);
        }
    }
}
