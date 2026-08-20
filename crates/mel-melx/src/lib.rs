//! Versioned MELX executable-music package support.
//!
//! The schema types in this crate are intentionally separate from compiler IR.

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::Path;

use mel_core::{Dynamic, Meter, Pitch, Rational, Scale, ScaleKind};
use mel_instrument::{
    PerformanceMusic, PerformancePrimitive, PerformanceProject, PerformanceTrack, PianoKey,
    PianoPrimitive, ScheduledPrimitive, Timeline, TimelineTrack,
};
use mel_ir::{Music, MusicLeaf, MusicProject, MusicTransform, MusicalPitch};

pub const FORMAT_VERSION: u16 = 1;
pub const SCORE_VERSION: u16 = 1;
pub const PERFORMANCE_VERSION: u16 = 2;
const SCORE_ENTRY: &str = "score.bin";
const PERFORMANCE_ENTRY: &str = "performance.bin";
const MANIFEST_ENTRY: &str = "manifest.json";

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RationalValue {
    pub numerator: i64,
    pub denominator: i64,
}

impl RationalValue {
    fn from_rational(value: Rational) -> Self {
        Self {
            numerator: value.numerator(),
            denominator: value.denominator(),
        }
    }
    pub fn to_rational(&self) -> Result<Rational, String> {
        Rational::new(self.numerator, self.denominator)
            .map_err(|message| format!("invalid rational value: {message}"))
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct InstrumentRequirement {
    pub kind: String,
    pub version: u16,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Manifest {
    pub format: String,
    pub format_version: u16,
    pub compiler: String,
    pub compiler_version: String,
    pub title: String,
    pub tempo_bpm: u32,
    pub meter: Option<Meter>,
    pub track_count: u32,
    pub logical_duration: RationalValue,
    pub instrument_requirements: Vec<InstrumentRequirement>,
    pub score_version: u16,
    pub performance_version: u16,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ExecutableScore {
    pub version: u16,
    pub tempo_bpm: u32,
    pub meter: Option<Meter>,
    pub tracks: Vec<ScoreTrack>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ScoreTrack {
    pub id: u32,
    pub name: String,
    pub instrument: InstrumentRequirement,
    pub scale: Option<ScaleData>,
    pub music: ScoreNode,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ScaleData {
    pub tonic: String,
    pub kind: String,
    pub intervals: Vec<i16>,
}

impl ScaleData {
    fn to_scale(&self) -> Result<Scale, String> {
        let kind = ScaleKind::parse(&self.kind)?;
        let scale = Scale::new(&self.tonic, kind)?;
        if self.intervals != kind.intervals() {
            return Err(format!("scale intervals do not match `{}`", self.kind));
        }
        Ok(scale)
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ScoreNode {
    Sequence(Vec<ScoreNode>),
    Parallel(Vec<ScoreNode>),
    Tone {
        pitch: ScorePitch,
        resolved_pitch: PitchData,
        duration: RationalValue,
        dynamic: String,
    },
    Rest {
        duration: RationalValue,
    },
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ScorePitch {
    Absolute(PitchData),
    Relative {
        step: u32,
        label: Option<String>,
        octave_shift: i8,
    },
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PitchData {
    pub chromatic_index: i16,
    pub cents_offset: i16,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PerformanceData {
    pub version: u16,
    pub source_score_fingerprint: u64,
    pub tracks: Vec<PerformanceTrackData>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PerformanceTrackData {
    pub score_track_id: u32,
    pub name: String,
    pub instrument: InstrumentRequirement,
    pub realizer_version: u16,
    pub primitives: Vec<PrimitiveData>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PrimitiveData {
    Piano(PianoPrimitiveData),
    Silence {
        onset: RationalValue,
        extent: RationalValue,
    },
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PianoPrimitiveData {
    Tone {
        onset: RationalValue,
        extent: RationalValue,
        key: u8,
        chromatic_index: u8,
        velocity: u8,
    },
    PedalDown {
        onset: RationalValue,
    },
    PedalUp {
        onset: RationalValue,
    },
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MelxPackage {
    pub manifest: Manifest,
    pub score: ExecutableScore,
    pub performance: PerformanceData,
}

impl MelxPackage {
    pub fn score_fingerprint(&self) -> Result<u64, String> {
        Ok(stable_score_fingerprint(&encode_score(&self.score)?))
    }

    pub fn from_compilation(
        title: impl Into<String>,
        project: &MusicProject,
        performance: &PerformanceProject,
    ) -> Result<Self, String> {
        if project.tracks.len() != performance.tracks.len() {
            return Err("score/performance track count mismatch".into());
        }
        for (score_track, performance_track) in project.tracks.iter().zip(&performance.tracks) {
            if !score_track
                .instrument
                .eq_ignore_ascii_case(&performance_track.instrument)
            {
                return Err(format!(
                    "score/performance instrument mismatch for track `{}`",
                    score_track.name
                ));
            }
        }
        let mut score_tracks = Vec::new();
        for (index, track) in project.tracks.iter().enumerate() {
            let id = u32::try_from(index).map_err(|_| "too many score tracks")?;
            let instrument = instrument_requirement(&track.instrument)?;
            let music = lower_score_node(&track.music, track.scale.as_ref(), 0)?;
            let scale = track.scale.as_ref().map(scale_data);
            score_tracks.push(ScoreTrack {
                id,
                name: track.name.clone(),
                instrument,
                scale,
                music,
            });
        }
        let score = ExecutableScore {
            version: SCORE_VERSION,
            tempo_bpm: project.tempo_bpm,
            meter: project.meter,
            tracks: score_tracks,
        };
        let score_fingerprint = stable_score_fingerprint(&encode_score(&score)?);
        let timeline = mel_instrument::lower_timeline(performance);
        let mut performance_tracks = Vec::new();
        for (index, track) in timeline.tracks.iter().enumerate() {
            let score_track = score
                .tracks
                .get(index)
                .ok_or("performance has an unknown score track")?;
            performance_tracks.push(PerformanceTrackData {
                score_track_id: score_track.id,
                name: track.name.clone(),
                instrument: score_track.instrument.clone(),
                realizer_version: 1,
                primitives: track
                    .events
                    .iter()
                    .map(primitive_data)
                    .collect::<Result<_, _>>()?,
            });
        }
        let performance = PerformanceData {
            version: PERFORMANCE_VERSION,
            source_score_fingerprint: score_fingerprint,
            tracks: performance_tracks,
        };
        let duration = score
            .tracks
            .iter()
            .map(|track| score_duration(&track.music))
            .fold(Rational::ZERO, Rational::max);
        let requirements = score
            .tracks
            .iter()
            .map(|track| track.instrument.clone())
            .collect::<BTreeSet<_>>()
            .into_iter()
            .collect();
        let package = Self {
            manifest: Manifest {
                format: "melx".into(),
                format_version: FORMAT_VERSION,
                compiler: "mel".into(),
                compiler_version: env!("CARGO_PKG_VERSION").into(),
                title: title.into(),
                tempo_bpm: project.tempo_bpm,
                meter: project.meter,
                track_count: u32::try_from(score.tracks.len()).map_err(|_| "too many tracks")?,
                logical_duration: RationalValue::from_rational(duration),
                instrument_requirements: requirements,
                score_version: SCORE_VERSION,
                performance_version: PERFORMANCE_VERSION,
            },
            score,
            performance,
        };
        package.validate()?;
        Ok(package)
    }

    pub fn write_to_path(&self, path: &Path) -> Result<(), String> {
        fs::write(path, self.to_bytes()?).map_err(|error| format!("{}: {error}", path.display()))
    }

    pub fn read_from_path(path: &Path) -> Result<Self, String> {
        let bytes = fs::read(path).map_err(|error| format!("{}: {error}", path.display()))?;
        Self::from_bytes(&bytes)
    }

    pub fn to_bytes(&self) -> Result<Vec<u8>, String> {
        self.validate()?;
        let entries = vec![
            (
                MANIFEST_ENTRY.to_string(),
                manifest_json(&self.manifest).into_bytes(),
            ),
            (SCORE_ENTRY.to_string(), encode_score(&self.score)?),
            (
                PERFORMANCE_ENTRY.to_string(),
                encode_performance(&self.performance)?,
            ),
        ];
        write_zip(&entries)
    }

    pub fn from_bytes(bytes: &[u8]) -> Result<Self, String> {
        let entries =
            read_zip(bytes).map_err(|message| format!("invalid MELX container: {message}"))?;
        let manifest_bytes = entries
            .get(MANIFEST_ENTRY)
            .ok_or("MELX is missing manifest.json")?;
        let manifest_text =
            std::str::from_utf8(manifest_bytes).map_err(|_| "manifest.json is not UTF-8")?;
        let manifest = parse_manifest(manifest_text)
            .map_err(|message| format!("invalid manifest JSON: {message}"))?;
        if manifest.format != "melx" {
            return Err(format!(
                "unknown format `{}`; expected `melx`",
                manifest.format
            ));
        }
        if manifest.format_version != FORMAT_VERSION {
            return Err(format!(
                "unsupported MELX format version {}; supported version is {FORMAT_VERSION}",
                manifest.format_version
            ));
        }
        let score_bytes = entries
            .get(SCORE_ENTRY)
            .ok_or("MELX is missing score.bin")?;
        let performance_bytes = entries
            .get(PERFORMANCE_ENTRY)
            .ok_or("MELX is missing performance.bin")?;
        let score = decode_score(score_bytes)
            .map_err(|message| format!("corrupt score payload: {message}"))?;
        let performance = decode_performance(performance_bytes)
            .map_err(|message| format!("corrupt performance payload: {message}"))?;
        let package = Self {
            manifest,
            score,
            performance,
        };
        package.validate()?;
        Ok(package)
    }

    pub fn validate(&self) -> Result<(), String> {
        if self.manifest.format != "melx" {
            return Err("manifest format must be `melx`".into());
        }
        if self.manifest.format_version != FORMAT_VERSION {
            return Err(format!(
                "unsupported MELX format version {}",
                self.manifest.format_version
            ));
        }
        if self.score.version != SCORE_VERSION || self.manifest.score_version != SCORE_VERSION {
            return Err("unsupported score representation version".into());
        }
        if self.performance.version != PERFORMANCE_VERSION
            || self.manifest.performance_version != PERFORMANCE_VERSION
        {
            return Err("unsupported performance representation version".into());
        }
        let actual_fingerprint = stable_score_fingerprint(&encode_score(&self.score)?);
        if self.performance.source_score_fingerprint != actual_fingerprint {
            return Err("performance snapshot does not match executable score".into());
        }
        if self.manifest.track_count as usize != self.score.tracks.len()
            || self.score.tracks.len() != self.performance.tracks.len()
        {
            return Err("manifest, score, and performance track counts disagree".into());
        }
        if self.manifest.tempo_bpm != self.score.tempo_bpm
            || self.manifest.meter != self.score.meter
        {
            return Err("manifest and score tempo/meter summaries disagree".into());
        }
        let declared_duration = self.manifest.logical_duration.to_rational()?;
        let score_duration = self
            .score
            .tracks
            .iter()
            .map(|track| score_duration(&track.music))
            .fold(Rational::ZERO, Rational::max);
        if declared_duration != score_duration {
            return Err("manifest and score logical durations disagree".into());
        }
        let score_ids: BTreeSet<_> = self.score.tracks.iter().map(|track| track.id).collect();
        if score_ids.len() != self.score.tracks.len() {
            return Err("duplicate score track id".into());
        }
        for track in &self.score.tracks {
            validate_instrument(&track.instrument)?;
            validate_score_node(&track.music, track.scale.as_ref())?;
            if let Some(scale) = &track.scale
                && scale.intervals.is_empty()
            {
                return Err(format!("track `{}` has an empty scale", track.name));
            }
            if let Some(scale) = &track.scale {
                let kind = ScaleKind::parse(&scale.kind).map_err(|_| {
                    format!("track `{}` has unknown scale `{}`", track.name, scale.kind)
                })?;
                if scale.intervals != kind.intervals() {
                    return Err(format!(
                        "track `{}` scale intervals do not match `{}`",
                        track.name, scale.kind
                    ));
                }
            }
        }
        let actual_requirements: BTreeSet<_> = self
            .score
            .tracks
            .iter()
            .map(|track| track.instrument.clone())
            .collect();
        let declared_requirements: BTreeSet<_> = self
            .manifest
            .instrument_requirements
            .iter()
            .cloned()
            .collect();
        if actual_requirements != declared_requirements {
            return Err("manifest instrument requirements disagree with score".into());
        }
        let mut performance_ids = BTreeSet::new();
        for track in &self.performance.tracks {
            if !score_ids.contains(&track.score_track_id) {
                return Err(format!(
                    "performance references unknown score track {}",
                    track.score_track_id
                ));
            }
            if !performance_ids.insert(track.score_track_id) {
                return Err(format!(
                    "duplicate performance track reference {}",
                    track.score_track_id
                ));
            }
            validate_instrument(&track.instrument)?;
            if track.realizer_version != 1 {
                return Err(format!(
                    "unsupported realizer version {} for track `{}`",
                    track.realizer_version, track.name
                ));
            }
            let score_track = self
                .score
                .tracks
                .iter()
                .find(|item| item.id == track.score_track_id)
                .expect("validated score id");
            if track.instrument != score_track.instrument {
                return Err(format!(
                    "instrument reference mismatch for track `{}`",
                    track.name
                ));
            }
            for primitive in &track.primitives {
                validate_primitive(primitive)?;
            }
        }
        Ok(())
    }

    pub fn to_timeline(&self) -> Result<Timeline, String> {
        self.validate()?;
        let tracks = self
            .performance
            .tracks
            .iter()
            .map(|track| {
                let events = track
                    .primitives
                    .iter()
                    .map(scheduled_primitive)
                    .collect::<Result<_, _>>()?;
                Ok(TimelineTrack {
                    name: track.name.clone(),
                    events,
                })
            })
            .collect::<Result<_, String>>()?;
        Ok(Timeline {
            tempo_bpm: self.manifest.tempo_bpm,
            tracks,
        })
    }

    /// Reconstructs validated Performance IR from the stored realization snapshot.
    ///
    /// MELX stores absolute onsets. Each event is therefore represented as an
    /// independent parallel branch with a leading silence when its onset is nonzero.
    pub fn to_performance(&self) -> Result<PerformanceProject, String> {
        let timeline = self.to_timeline()?;
        let tracks = timeline
            .tracks
            .into_iter()
            .zip(&self.performance.tracks)
            .map(|(track, stored)| {
                let branches = track
                    .events
                    .into_iter()
                    .map(|event| {
                        let primitive = PerformanceMusic::Primitive(event.primitive);
                        if event.start == Rational::ZERO {
                            primitive
                        } else {
                            PerformanceMusic::Sequence(vec![
                                PerformanceMusic::Primitive(PerformancePrimitive::Silence {
                                    duration: event.start,
                                }),
                                primitive,
                            ])
                        }
                    })
                    .collect();
                PerformanceTrack {
                    name: track.name,
                    instrument: stored.instrument.kind.clone(),
                    music: PerformanceMusic::Parallel(branches),
                }
            })
            .collect();
        Ok(PerformanceProject {
            tempo_bpm: timeline.tempo_bpm,
            tracks,
        })
    }

    #[must_use]
    pub fn inspect_text(&self) -> String {
        let meter = self.manifest.meter.map_or_else(
            || "none".into(),
            |m| format!("{}/{}", m.numerator, m.denominator),
        );
        let scales = self
            .score
            .tracks
            .iter()
            .filter_map(|track| {
                track
                    .scale
                    .as_ref()
                    .map(|scale| format!("{} {}", scale.tonic, scale.kind))
            })
            .collect::<Vec<_>>()
            .join(", ");
        let instruments = self
            .manifest
            .instrument_requirements
            .iter()
            .map(|item| format!("{}@{}", item.kind, item.version))
            .collect::<Vec<_>>()
            .join(", ");
        let primitive_count: usize = self
            .performance
            .tracks
            .iter()
            .map(|track| track.primitives.len())
            .sum();
        let mut output = format!(
            "MELX version: {}\nCompiler: {} {}\nTitle: {}\nScore fingerprint: {:016x}\nTempo: {} BPM\nMeter: {}\nScale: {}\nTracks: {}\nInstruments: {}\nLogical duration: {}/{} beats\nPerformance primitives: {}\nScore:\n",
            self.manifest.format_version,
            self.manifest.compiler,
            self.manifest.compiler_version,
            self.manifest.title,
            self.performance.source_score_fingerprint,
            self.manifest.tempo_bpm,
            meter,
            if scales.is_empty() { "none" } else { &scales },
            self.manifest.track_count,
            instruments,
            self.manifest.logical_duration.numerator,
            self.manifest.logical_duration.denominator,
            primitive_count
        );
        for track in &self.score.tracks {
            output.push_str(&format!(
                "Track {} on {}\n",
                track.name, track.instrument.kind
            ));
            write_score_tree(&track.music, 1, &mut output);
        }
        output
    }
}

impl Ord for InstrumentRequirement {
    fn cmp(&self, other: &Self) -> std::cmp::Ordering {
        (&self.kind, self.version).cmp(&(&other.kind, other.version))
    }
}
impl PartialOrd for InstrumentRequirement {
    fn partial_cmp(&self, other: &Self) -> Option<std::cmp::Ordering> {
        Some(self.cmp(other))
    }
}

fn instrument_requirement(name: &str) -> Result<InstrumentRequirement, String> {
    if name.eq_ignore_ascii_case("Piano") {
        Ok(InstrumentRequirement {
            kind: "piano".into(),
            version: 1,
        })
    } else {
        Err(format!("unsupported instrument `{name}` for MELX v1"))
    }
}

fn validate_instrument(instrument: &InstrumentRequirement) -> Result<(), String> {
    if instrument.kind == "piano" && instrument.version == 1 {
        Ok(())
    } else {
        Err(format!(
            "unsupported instrument requirement `{}@{}`",
            instrument.kind, instrument.version
        ))
    }
}

/// Stable FNV-1a 64-bit fingerprint for accidental stale-snapshot detection.
/// This is deliberately not a cryptographic signature.
#[must_use]
pub fn stable_score_fingerprint(canonical_score_bytes: &[u8]) -> u64 {
    let mut hash = 0xcbf2_9ce4_8422_2325_u64;
    for byte in canonical_score_bytes {
        hash ^= u64::from(*byte);
        hash = hash.wrapping_mul(0x0000_0100_0000_01b3);
    }
    hash
}

fn scale_data(scale: &Scale) -> ScaleData {
    ScaleData {
        tonic: scale.root_name.clone(),
        kind: scale_kind_name(scale.kind).into(),
        intervals: scale.kind.intervals().to_vec(),
    }
}

fn scale_kind_name(kind: ScaleKind) -> &'static str {
    match kind {
        ScaleKind::Major => "major",
        ScaleKind::Minor => "minor",
        ScaleKind::Pentatonic => "pentatonic",
        ScaleKind::Chromatic => "chromatic",
        ScaleKind::WholeTone => "whole_tone",
    }
}

fn lower_score_node(
    music: &Music,
    scale: Option<&Scale>,
    transpose: i16,
) -> Result<ScoreNode, String> {
    match music {
        Music::Leaf {
            leaf: MusicLeaf::Rest { duration },
            ..
        } => Ok(ScoreNode::Rest {
            duration: RationalValue::from_rational(*duration),
        }),
        Music::Leaf {
            leaf:
                MusicLeaf::Tone {
                    pitch,
                    duration,
                    dynamic,
                },
            ..
        } => {
            let mut resolved = resolve_pitch(pitch, scale)?;
            resolved.chromatic_index = resolved
                .chromatic_index
                .checked_add(transpose)
                .ok_or("transposed pitch overflow")?;
            Ok(ScoreNode::Tone {
                pitch: score_pitch(pitch, scale, resolved)?,
                resolved_pitch: PitchData {
                    chromatic_index: resolved.chromatic_index,
                    cents_offset: resolved.cents_offset,
                },
                duration: RationalValue::from_rational(*duration),
                dynamic: dynamic_name(*dynamic).into(),
            })
        }
        Music::Sequence(items) => Ok(ScoreNode::Sequence(
            items
                .iter()
                .map(|item| lower_score_node(item, scale, transpose))
                .collect::<Result<_, _>>()?,
        )),
        Music::Parallel(items) => Ok(ScoreNode::Parallel(
            items
                .iter()
                .map(|item| lower_score_node(item, scale, transpose))
                .collect::<Result<_, _>>()?,
        )),
        Music::Bar { music, .. } => lower_score_node(music, scale, transpose),
        Music::Transform {
            transform: MusicTransform::Repeat(times),
            music,
        } => {
            let lowered = lower_score_node(music, scale, transpose)?;
            Ok(ScoreNode::Sequence(
                (0..*times).map(|_| lowered.clone()).collect(),
            ))
        }
        Music::Transform {
            transform: MusicTransform::Transpose(semitones),
            music,
        } => {
            let transpose = transpose
                .checked_add(*semitones)
                .ok_or("transpose interval overflow")?;
            lower_score_node(music, scale, transpose)
        }
        Music::Transform {
            transform: MusicTransform::Reverse,
            music,
        } => lower_score_node(music, scale, transpose),
        Music::Transform {
            transform: MusicTransform::Stretch(_),
            music,
        } => lower_score_node(music, scale, transpose),
    }
}

fn resolve_pitch(pitch: &MusicalPitch, scale: Option<&Scale>) -> Result<Pitch, String> {
    match pitch {
        MusicalPitch::Absolute(pitch) => Ok(*pitch),
        MusicalPitch::ScaleStep { step, octave_shift } => scale
            .ok_or("relative pitch requires a scale")?
            .resolve_step(*step, *octave_shift),
        MusicalPitch::ScaleLabel {
            label,
            octave_shift,
        } => {
            let scale = scale.ok_or("scale label requires a scale")?;
            scale.resolve_step(scale.step_for_label(label)?, *octave_shift)
        }
    }
}

fn score_pitch(
    pitch: &MusicalPitch,
    scale: Option<&Scale>,
    resolved: Pitch,
) -> Result<ScorePitch, String> {
    match pitch {
        MusicalPitch::Absolute(pitch) => Ok(ScorePitch::Absolute(PitchData {
            chromatic_index: pitch.chromatic_index,
            cents_offset: pitch.cents_offset,
        })),
        MusicalPitch::ScaleStep { .. } | MusicalPitch::ScaleLabel { .. } => {
            let scale = scale.ok_or("relative score pitch requires a scale")?;
            let (step, octave_shift, label) = scale
                .canonical_relative(resolved)
                .ok_or("relative score pitch cannot be represented in its scale")?;
            Ok(ScorePitch::Relative {
                step: step as u32,
                label: Some(label.into()),
                octave_shift,
            })
        }
    }
}

const fn dynamic_name(dynamic: Dynamic) -> &'static str {
    match dynamic {
        Dynamic::Pp => "pp",
        Dynamic::P => "p",
        Dynamic::Mp => "mp",
        Dynamic::Mf => "mf",
        Dynamic::F => "f",
        Dynamic::Ff => "ff",
    }
}

fn score_duration(node: &ScoreNode) -> Rational {
    match node {
        ScoreNode::Tone { duration, .. } | ScoreNode::Rest { duration } => {
            duration.to_rational().expect("validated compiler rational")
        }
        ScoreNode::Sequence(items) => items
            .iter()
            .fold(Rational::ZERO, |sum, item| sum + score_duration(item)),
        ScoreNode::Parallel(items) => items
            .iter()
            .map(score_duration)
            .fold(Rational::ZERO, Rational::max),
    }
}

fn primitive_data(event: &ScheduledPrimitive) -> Result<PrimitiveData, String> {
    let onset = RationalValue::from_rational(event.start);
    match &event.primitive {
        PerformancePrimitive::Piano(PianoPrimitive::Tone {
            key,
            duration,
            velocity,
        }) => Ok(PrimitiveData::Piano(PianoPrimitiveData::Tone {
            onset,
            extent: RationalValue::from_rational(*duration),
            key: key.0,
            chromatic_index: key.chromatic_index(),
            velocity: *velocity,
        })),
        PerformancePrimitive::Piano(PianoPrimitive::PedalDown) => {
            Ok(PrimitiveData::Piano(PianoPrimitiveData::PedalDown {
                onset,
            }))
        }
        PerformancePrimitive::Piano(PianoPrimitive::PedalUp) => {
            Ok(PrimitiveData::Piano(PianoPrimitiveData::PedalUp { onset }))
        }
        PerformancePrimitive::Silence { duration } => Ok(PrimitiveData::Silence {
            onset,
            extent: RationalValue::from_rational(*duration),
        }),
    }
}

fn scheduled_primitive(data: &PrimitiveData) -> Result<ScheduledPrimitive, String> {
    match data {
        PrimitiveData::Piano(PianoPrimitiveData::Tone {
            onset,
            extent,
            key,
            chromatic_index,
            velocity,
        }) => {
            let piano_key = PianoKey(*key);
            if piano_key.chromatic_index() != *chromatic_index {
                return Err("Piano key/chromatic pitch mismatch".into());
            }
            Ok(ScheduledPrimitive {
                start: onset.to_rational()?,
                primitive: PerformancePrimitive::Piano(PianoPrimitive::Tone {
                    key: piano_key,
                    duration: extent.to_rational()?,
                    velocity: *velocity,
                }),
            })
        }
        PrimitiveData::Piano(PianoPrimitiveData::PedalDown { onset }) => Ok(ScheduledPrimitive {
            start: onset.to_rational()?,
            primitive: PerformancePrimitive::Piano(PianoPrimitive::PedalDown),
        }),
        PrimitiveData::Piano(PianoPrimitiveData::PedalUp { onset }) => Ok(ScheduledPrimitive {
            start: onset.to_rational()?,
            primitive: PerformancePrimitive::Piano(PianoPrimitive::PedalUp),
        }),
        PrimitiveData::Silence { onset, extent } => Ok(ScheduledPrimitive {
            start: onset.to_rational()?,
            primitive: PerformancePrimitive::Silence {
                duration: extent.to_rational()?,
            },
        }),
    }
}

fn validate_score_node(node: &ScoreNode, scale_data: Option<&ScaleData>) -> Result<(), String> {
    match node {
        ScoreNode::Tone {
            duration,
            pitch,
            dynamic,
            resolved_pitch,
        } => {
            if !duration.to_rational()?.is_positive() {
                return Err("score tone duration must be positive".into());
            }
            if Dynamic::parse(dynamic).is_err() {
                return Err(format!("invalid score dynamic `{dynamic}`"));
            }
            let resolved = Pitch {
                chromatic_index: resolved_pitch.chromatic_index,
                cents_offset: resolved_pitch.cents_offset,
            };
            match pitch {
                ScorePitch::Absolute(intent) => {
                    if intent != resolved_pitch {
                        return Err(
                            "absolute pitch intent does not match resolved pitch cache".into()
                        );
                    }
                }
                ScorePitch::Relative {
                    step,
                    label,
                    octave_shift,
                } => {
                    if *step == 0 {
                        return Err("scale steps start at 1".into());
                    }
                    let scale = scale_data
                        .ok_or("relative score pitch requires track scale")?
                        .to_scale()?;
                    if let Some(label) = label
                        && scale.step_for_label(label)? != *step as usize
                    {
                        return Err(format!(
                            "scale label `{label}` is inconsistent with scale step {step}"
                        ));
                    }
                    if scale.resolve_step(*step as usize, *octave_shift)? != resolved {
                        return Err(
                            "resolved pitch cache is inconsistent with relative pitch intent"
                                .into(),
                        );
                    }
                }
            }
        }
        ScoreNode::Rest { duration } => {
            if !duration.to_rational()?.is_positive() {
                return Err("score rest duration must be positive".into());
            }
        }
        ScoreNode::Sequence(items) | ScoreNode::Parallel(items) => {
            for item in items {
                validate_score_node(item, scale_data)?;
            }
        }
    }
    Ok(())
}

fn validate_primitive(data: &PrimitiveData) -> Result<(), String> {
    match data {
        PrimitiveData::Piano(PianoPrimitiveData::Tone {
            onset,
            extent,
            key,
            chromatic_index,
            velocity,
        }) => {
            onset.to_rational()?;
            if !extent.to_rational()?.is_positive() {
                return Err("PianoTone extent must be positive".into());
            }
            if !(1..=88).contains(key) || *chromatic_index != key + 20 {
                return Err("invalid PianoTone key mapping".into());
            }
            if *velocity == 0 || *velocity > 127 {
                return Err("invalid PianoTone velocity".into());
            }
        }
        PrimitiveData::Piano(
            PianoPrimitiveData::PedalDown { onset } | PianoPrimitiveData::PedalUp { onset },
        ) => {
            onset.to_rational()?;
        }
        PrimitiveData::Silence { onset, extent } => {
            onset.to_rational()?;
            if !extent.to_rational()?.is_positive() {
                return Err("silence extent must be positive".into());
            }
        }
    }
    Ok(())
}

fn write_score_tree(node: &ScoreNode, depth: usize, output: &mut String) {
    let indent = "  ".repeat(depth);
    match node {
        ScoreNode::Sequence(items) => {
            output.push_str(&format!("{indent}Sequence\n"));
            for item in items {
                write_score_tree(item, depth + 1, output);
            }
        }
        ScoreNode::Parallel(items) => {
            output.push_str(&format!("{indent}Parallel\n"));
            for item in items {
                write_score_tree(item, depth + 1, output);
            }
        }
        ScoreNode::Tone {
            pitch,
            resolved_pitch,
            duration,
            dynamic,
        } => output.push_str(&format!(
            "{indent}Tone {pitch:?} -> chromatic {} duration {}/{} {dynamic}\n",
            resolved_pitch.chromatic_index, duration.numerator, duration.denominator
        )),
        ScoreNode::Rest { duration } => output.push_str(&format!(
            "{indent}Rest duration {}/{}\n",
            duration.numerator, duration.denominator
        )),
    }
}

// Stable schema binary codecs. These encode schema fields, never compiler structs.
fn encode_score(score: &ExecutableScore) -> Result<Vec<u8>, String> {
    let mut e = Encoder::new(b"MSCR");
    e.u16(score.version);
    e.u32(score.tempo_bpm);
    e.meter(score.meter);
    e.len(score.tracks.len())?;
    for track in &score.tracks {
        e.u32(track.id);
        e.string(&track.name)?;
        e.instrument(&track.instrument)?;
        e.scale(track.scale.as_ref())?;
        e.score_node(&track.music)?;
    }
    Ok(e.finish())
}

fn decode_score(bytes: &[u8]) -> Result<ExecutableScore, String> {
    let mut d = Decoder::new(bytes, b"MSCR")?;
    let version = d.u16()?;
    if version != SCORE_VERSION {
        return Err(format!("unsupported score version {version}"));
    }
    let tempo_bpm = d.u32()?;
    let meter = d.meter()?;
    let count = d.len()?;
    let mut tracks = Vec::with_capacity(count);
    for _ in 0..count {
        tracks.push(ScoreTrack {
            id: d.u32()?,
            name: d.string()?,
            instrument: d.instrument()?,
            scale: d.scale()?,
            music: d.score_node()?,
        });
    }
    d.finish()?;
    Ok(ExecutableScore {
        version,
        tempo_bpm,
        meter,
        tracks,
    })
}

fn encode_performance(performance: &PerformanceData) -> Result<Vec<u8>, String> {
    let mut e = Encoder::new(b"MPER");
    e.u16(performance.version);
    e.u64(performance.source_score_fingerprint);
    e.len(performance.tracks.len())?;
    for track in &performance.tracks {
        e.u32(track.score_track_id);
        e.string(&track.name)?;
        e.instrument(&track.instrument)?;
        e.u16(track.realizer_version);
        e.len(track.primitives.len())?;
        for primitive in &track.primitives {
            e.primitive(primitive)?;
        }
    }
    Ok(e.finish())
}
fn decode_performance(bytes: &[u8]) -> Result<PerformanceData, String> {
    let mut d = Decoder::new(bytes, b"MPER")?;
    let version = d.u16()?;
    if version != PERFORMANCE_VERSION {
        return Err(format!("unsupported performance version {version}"));
    }
    let source_score_fingerprint = d.u64()?;
    let count = d.len()?;
    let mut tracks = Vec::with_capacity(count);
    for _ in 0..count {
        let score_track_id = d.u32()?;
        let name = d.string()?;
        let instrument = d.instrument()?;
        let realizer_version = d.u16()?;
        let n = d.len()?;
        let mut primitives = Vec::with_capacity(n);
        for _ in 0..n {
            primitives.push(d.primitive()?);
        }
        tracks.push(PerformanceTrackData {
            score_track_id,
            name,
            instrument,
            realizer_version,
            primitives,
        });
    }
    d.finish()?;
    Ok(PerformanceData {
        version,
        source_score_fingerprint,
        tracks,
    })
}

struct Encoder {
    bytes: Vec<u8>,
}
impl Encoder {
    fn new(magic: &[u8; 4]) -> Self {
        Self {
            bytes: magic.to_vec(),
        }
    }
    fn finish(self) -> Vec<u8> {
        self.bytes
    }
    fn u8(&mut self, v: u8) {
        self.bytes.push(v)
    }
    fn i8(&mut self, v: i8) {
        self.u8(v as u8)
    }
    fn u16(&mut self, v: u16) {
        self.bytes.extend_from_slice(&v.to_be_bytes())
    }
    fn i16(&mut self, v: i16) {
        self.bytes.extend_from_slice(&v.to_be_bytes())
    }
    fn u32(&mut self, v: u32) {
        self.bytes.extend_from_slice(&v.to_be_bytes())
    }
    fn u64(&mut self, v: u64) {
        self.bytes.extend_from_slice(&v.to_be_bytes())
    }
    fn i64(&mut self, v: i64) {
        self.bytes.extend_from_slice(&v.to_be_bytes())
    }
    fn len(&mut self, n: usize) -> Result<(), String> {
        self.u32(n.try_into().map_err(|_| "schema collection is too large")?);
        Ok(())
    }
    fn string(&mut self, s: &str) -> Result<(), String> {
        self.len(s.len())?;
        self.bytes.extend_from_slice(s.as_bytes());
        Ok(())
    }
    fn rational(&mut self, r: &RationalValue) {
        self.i64(r.numerator);
        self.i64(r.denominator)
    }
    fn meter(&mut self, m: Option<Meter>) {
        match m {
            Some(m) => {
                self.u8(1);
                self.u32(m.numerator);
                self.u32(m.denominator)
            }
            None => self.u8(0),
        }
    }
    fn instrument(&mut self, i: &InstrumentRequirement) -> Result<(), String> {
        self.string(&i.kind)?;
        self.u16(i.version);
        Ok(())
    }
    fn scale(&mut self, s: Option<&ScaleData>) -> Result<(), String> {
        match s {
            Some(s) => {
                self.u8(1);
                self.string(&s.tonic)?;
                self.string(&s.kind)?;
                self.len(s.intervals.len())?;
                for i in &s.intervals {
                    self.i16(*i);
                }
            }
            None => self.u8(0),
        }
        Ok(())
    }
    fn pitch(&mut self, p: &ScorePitch) -> Result<(), String> {
        match p {
            ScorePitch::Absolute(p) => {
                self.u8(1);
                self.i16(p.chromatic_index);
                self.i16(p.cents_offset)
            }
            ScorePitch::Relative {
                step,
                label,
                octave_shift,
            } => {
                self.u8(2);
                self.u32(*step);
                match label {
                    Some(label) => {
                        self.u8(1);
                        self.string(label)?;
                    }
                    None => self.u8(0),
                }
                self.i8(*octave_shift);
            }
        }
        Ok(())
    }
    fn score_node(&mut self, n: &ScoreNode) -> Result<(), String> {
        match n {
            ScoreNode::Sequence(v) => {
                self.u8(1);
                self.len(v.len())?;
                for n in v {
                    self.score_node(n)?;
                }
            }
            ScoreNode::Parallel(v) => {
                self.u8(2);
                self.len(v.len())?;
                for n in v {
                    self.score_node(n)?;
                }
            }
            ScoreNode::Tone {
                pitch,
                resolved_pitch,
                duration,
                dynamic,
            } => {
                self.u8(3);
                self.pitch(pitch)?;
                self.i16(resolved_pitch.chromatic_index);
                self.i16(resolved_pitch.cents_offset);
                self.rational(duration);
                self.string(dynamic)?
            }
            ScoreNode::Rest { duration } => {
                self.u8(4);
                self.rational(duration)
            }
        }
        Ok(())
    }
    fn primitive(&mut self, p: &PrimitiveData) -> Result<(), String> {
        match p {
            PrimitiveData::Piano(PianoPrimitiveData::Tone {
                onset,
                extent,
                key,
                chromatic_index,
                velocity,
            }) => {
                self.u8(1);
                self.rational(onset);
                self.rational(extent);
                self.u8(*key);
                self.u8(*chromatic_index);
                self.u8(*velocity)
            }
            PrimitiveData::Piano(PianoPrimitiveData::PedalDown { onset }) => {
                self.u8(2);
                self.rational(onset)
            }
            PrimitiveData::Piano(PianoPrimitiveData::PedalUp { onset }) => {
                self.u8(3);
                self.rational(onset)
            }
            PrimitiveData::Silence { onset, extent } => {
                self.u8(4);
                self.rational(onset);
                self.rational(extent)
            }
        }
        Ok(())
    }
}

struct Decoder<'a> {
    bytes: &'a [u8],
    cursor: usize,
}
impl<'a> Decoder<'a> {
    fn new(bytes: &'a [u8], magic: &[u8; 4]) -> Result<Self, String> {
        if bytes.get(..4) != Some(magic) {
            return Err("invalid schema magic".into());
        }
        Ok(Self { bytes, cursor: 4 })
    }
    fn take(&mut self, n: usize) -> Result<&'a [u8], String> {
        let end = self
            .cursor
            .checked_add(n)
            .ok_or("payload offset overflow")?;
        let out = self
            .bytes
            .get(self.cursor..end)
            .ok_or("unexpected end of payload")?;
        self.cursor = end;
        Ok(out)
    }
    fn u8(&mut self) -> Result<u8, String> {
        Ok(self.take(1)?[0])
    }
    fn i8(&mut self) -> Result<i8, String> {
        Ok(self.u8()? as i8)
    }
    fn u16(&mut self) -> Result<u16, String> {
        Ok(u16::from_be_bytes(
            self.take(2)?.try_into().expect("length checked"),
        ))
    }
    fn i16(&mut self) -> Result<i16, String> {
        Ok(i16::from_be_bytes(
            self.take(2)?.try_into().expect("length checked"),
        ))
    }
    fn u32(&mut self) -> Result<u32, String> {
        Ok(u32::from_be_bytes(
            self.take(4)?.try_into().expect("length checked"),
        ))
    }
    fn u64(&mut self) -> Result<u64, String> {
        Ok(u64::from_be_bytes(
            self.take(8)?.try_into().expect("length checked"),
        ))
    }
    fn i64(&mut self) -> Result<i64, String> {
        Ok(i64::from_be_bytes(
            self.take(8)?.try_into().expect("length checked"),
        ))
    }
    fn len(&mut self) -> Result<usize, String> {
        usize::try_from(self.u32()?).map_err(|_| "invalid schema length".into())
    }
    fn string(&mut self) -> Result<String, String> {
        let n = self.len()?;
        String::from_utf8(self.take(n)?.to_vec()).map_err(|_| "schema string is not UTF-8".into())
    }
    fn rational(&mut self) -> Result<RationalValue, String> {
        let r = RationalValue {
            numerator: self.i64()?,
            denominator: self.i64()?,
        };
        r.to_rational()?;
        Ok(r)
    }
    fn meter(&mut self) -> Result<Option<Meter>, String> {
        match self.u8()? {
            0 => Ok(None),
            1 => Ok(Some(Meter::new(self.u32()?, self.u32()?)?)),
            tag => Err(format!("invalid meter tag {tag}")),
        }
    }
    fn instrument(&mut self) -> Result<InstrumentRequirement, String> {
        Ok(InstrumentRequirement {
            kind: self.string()?,
            version: self.u16()?,
        })
    }
    fn scale(&mut self) -> Result<Option<ScaleData>, String> {
        match self.u8()? {
            0 => Ok(None),
            1 => {
                let tonic = self.string()?;
                let kind = self.string()?;
                let n = self.len()?;
                let mut intervals = Vec::with_capacity(n);
                for _ in 0..n {
                    intervals.push(self.i16()?);
                }
                Ok(Some(ScaleData {
                    tonic,
                    kind,
                    intervals,
                }))
            }
            tag => Err(format!("invalid scale tag {tag}")),
        }
    }
    fn pitch(&mut self) -> Result<ScorePitch, String> {
        match self.u8()? {
            1 => Ok(ScorePitch::Absolute(PitchData {
                chromatic_index: self.i16()?,
                cents_offset: self.i16()?,
            })),
            2 => {
                let step = self.u32()?;
                let label = match self.u8()? {
                    0 => None,
                    1 => Some(self.string()?),
                    tag => return Err(format!("invalid relative pitch label tag {tag}")),
                };
                Ok(ScorePitch::Relative {
                    step,
                    label,
                    octave_shift: self.i8()?,
                })
            }
            tag => Err(format!("invalid score pitch tag {tag}")),
        }
    }
    fn score_node(&mut self) -> Result<ScoreNode, String> {
        match self.u8()? {
            1 | 2 => {
                let tag = self.bytes[self.cursor - 1];
                let n = self.len()?;
                let mut items = Vec::with_capacity(n);
                for _ in 0..n {
                    items.push(self.score_node()?);
                }
                if tag == 1 {
                    Ok(ScoreNode::Sequence(items))
                } else {
                    Ok(ScoreNode::Parallel(items))
                }
            }
            3 => Ok(ScoreNode::Tone {
                pitch: self.pitch()?,
                resolved_pitch: PitchData {
                    chromatic_index: self.i16()?,
                    cents_offset: self.i16()?,
                },
                duration: self.rational()?,
                dynamic: self.string()?,
            }),
            4 => Ok(ScoreNode::Rest {
                duration: self.rational()?,
            }),
            tag => Err(format!("invalid score node tag {tag}")),
        }
    }
    fn primitive(&mut self) -> Result<PrimitiveData, String> {
        match self.u8()? {
            1 => Ok(PrimitiveData::Piano(PianoPrimitiveData::Tone {
                onset: self.rational()?,
                extent: self.rational()?,
                key: self.u8()?,
                chromatic_index: self.u8()?,
                velocity: self.u8()?,
            })),
            2 => Ok(PrimitiveData::Piano(PianoPrimitiveData::PedalDown {
                onset: self.rational()?,
            })),
            3 => Ok(PrimitiveData::Piano(PianoPrimitiveData::PedalUp {
                onset: self.rational()?,
            })),
            4 => Ok(PrimitiveData::Silence {
                onset: self.rational()?,
                extent: self.rational()?,
            }),
            tag => Err(format!("invalid performance primitive tag {tag}")),
        }
    }
    fn finish(&self) -> Result<(), String> {
        if self.cursor == self.bytes.len() {
            Ok(())
        } else {
            Err("trailing bytes in schema payload".into())
        }
    }
}

fn manifest_json(m: &Manifest) -> String {
    let meter = m.meter.map_or_else(
        || "null".into(),
        |v| format!("\"{}/{}\"", v.numerator, v.denominator),
    );
    let instruments = m
        .instrument_requirements
        .iter()
        .map(|i| format!("\"{}@{}\"", json_escape(&i.kind), i.version))
        .collect::<Vec<_>>()
        .join(",");
    format!(
        "{{\n  \"format\": \"{}\",\n  \"format_version\": {},\n  \"compiler\": \"{}\",\n  \"compiler_version\": \"{}\",\n  \"title\": \"{}\",\n  \"tempo_bpm\": {},\n  \"meter\": {},\n  \"track_count\": {},\n  \"logical_duration\": \"{}/{}\",\n  \"instrument_requirements\": [{}],\n  \"score_version\": {},\n  \"performance_version\": {}\n}}\n",
        m.format,
        m.format_version,
        m.compiler,
        m.compiler_version,
        json_escape(&m.title),
        m.tempo_bpm,
        meter,
        m.track_count,
        m.logical_duration.numerator,
        m.logical_duration.denominator,
        instruments,
        m.score_version,
        m.performance_version
    )
}
fn json_escape(s: &str) -> String {
    s.chars()
        .flat_map(|c| match c {
            '"' => "\\\"".chars().collect::<Vec<_>>(),
            '\\' => "\\\\".chars().collect(),
            c => vec![c],
        })
        .collect()
}

fn parse_manifest(text: &str) -> Result<Manifest, String> {
    let t = text.trim();
    if !t.starts_with('{') || !t.ends_with('}') {
        return Err("expected a JSON object".into());
    }
    let format = json_string(t, "format")?;
    let format_version = json_u16(t, "format_version")?;
    let compiler = json_string(t, "compiler")?;
    let compiler_version = json_string(t, "compiler_version")?;
    let title = json_string(t, "title")?;
    let tempo_bpm = json_u32(t, "tempo_bpm")?;
    let track_count = json_u32(t, "track_count")?;
    let score_version = json_u16(t, "score_version")?;
    let performance_version = json_u16(t, "performance_version")?;
    let meter = match json_optional_string(t, "meter")? {
        Some(v) => {
            let (a, b) = v.split_once('/').ok_or("invalid meter summary")?;
            Some(Meter::new(
                a.parse().map_err(|_| "invalid meter numerator")?,
                b.parse().map_err(|_| "invalid meter denominator")?,
            )?)
        }
        None => None,
    };
    let duration = json_string(t, "logical_duration")?;
    let logical_duration = RationalValue::from_rational(Rational::parse(&duration)?);
    let instrument_requirements = json_string_array(t, "instrument_requirements")?
        .into_iter()
        .map(|v| {
            let (kind, version) = v.rsplit_once('@').ok_or("invalid instrument requirement")?;
            Ok(InstrumentRequirement {
                kind: kind.into(),
                version: version.parse().map_err(|_| "invalid instrument version")?,
            })
        })
        .collect::<Result<_, String>>()?;
    Ok(Manifest {
        format,
        format_version,
        compiler,
        compiler_version,
        title,
        tempo_bpm,
        meter,
        track_count,
        logical_duration,
        instrument_requirements,
        score_version,
        performance_version,
    })
}
fn value_start<'a>(text: &'a str, key: &str) -> Result<&'a str, String> {
    let marker = format!("\"{key}\"");
    let pos = text
        .find(&marker)
        .ok_or_else(|| format!("missing `{key}`"))?;
    let rest = &text[pos + marker.len()..];
    let colon = rest
        .find(':')
        .ok_or_else(|| format!("missing colon after `{key}`"))?;
    Ok(rest[colon + 1..].trim_start())
}
fn parse_json_string(rest: &str) -> Result<(String, usize), String> {
    if !rest.starts_with('"') {
        return Err("expected JSON string".into());
    }
    let mut out = String::new();
    let mut escape = false;
    for (i, c) in rest[1..].char_indices() {
        if escape {
            match c {
                '"' | '\\' => out.push(c),
                _ => return Err("unsupported JSON escape".into()),
            }
            escape = false;
        } else if c == '\\' {
            escape = true;
        } else if c == '"' {
            return Ok((out, i + 2));
        } else {
            out.push(c);
        }
    }
    Err("unterminated JSON string".into())
}
fn json_string(text: &str, key: &str) -> Result<String, String> {
    parse_json_string(value_start(text, key)?)
        .map(|v| v.0)
        .map_err(|e| format!("`{key}`: {e}"))
}
fn json_optional_string(text: &str, key: &str) -> Result<Option<String>, String> {
    let rest = value_start(text, key)?;
    if rest.starts_with("null") {
        Ok(None)
    } else {
        Ok(Some(parse_json_string(rest)?.0))
    }
}
fn json_u32(text: &str, key: &str) -> Result<u32, String> {
    let rest = value_start(text, key)?;
    let end = rest
        .find(|c: char| !c.is_ascii_digit())
        .unwrap_or(rest.len());
    if end == 0 {
        return Err(format!("`{key}` must be an unsigned integer"));
    }
    rest[..end].parse().map_err(|_| format!("invalid `{key}`"))
}
fn json_u16(text: &str, key: &str) -> Result<u16, String> {
    json_u32(text, key)?
        .try_into()
        .map_err(|_| format!("`{key}` is out of range"))
}
fn json_string_array(text: &str, key: &str) -> Result<Vec<String>, String> {
    let mut rest = value_start(text, key)?;
    if !rest.starts_with('[') {
        return Err(format!("`{key}` must be an array"));
    }
    rest = &rest[1..];
    let mut out = Vec::new();
    loop {
        rest = rest.trim_start();
        if rest.starts_with(']') {
            return Ok(out);
        }
        let (value, used) = parse_json_string(rest)?;
        out.push(value);
        rest = &rest[used..];
        rest = rest.trim_start();
        if rest.starts_with(',') {
            rest = &rest[1..];
        } else if !rest.starts_with(']') {
            return Err(format!("invalid `{key}` array"));
        }
    }
}

// Minimal standards-compatible ZIP writer/reader using uncompressed entries.
fn write_zip(entries: &[(String, Vec<u8>)]) -> Result<Vec<u8>, String> {
    let mut out = Vec::new();
    let mut central = Vec::new();
    for (name, data) in entries {
        let name_bytes = name.as_bytes();
        let name_len: u16 = name_bytes
            .len()
            .try_into()
            .map_err(|_| "ZIP entry name too long")?;
        let size: u32 = data.len().try_into().map_err(|_| "ZIP entry too large")?;
        let offset: u32 = out
            .len()
            .try_into()
            .map_err(|_| "MELX container too large")?;
        let crc = crc32(data);
        out.extend_from_slice(&0x0403_4b50_u32.to_le_bytes());
        out.extend_from_slice(&20_u16.to_le_bytes());
        out.extend_from_slice(&0_u16.to_le_bytes());
        out.extend_from_slice(&0_u16.to_le_bytes());
        out.extend_from_slice(&0_u16.to_le_bytes());
        out.extend_from_slice(&0_u16.to_le_bytes());
        out.extend_from_slice(&crc.to_le_bytes());
        out.extend_from_slice(&size.to_le_bytes());
        out.extend_from_slice(&size.to_le_bytes());
        out.extend_from_slice(&name_len.to_le_bytes());
        out.extend_from_slice(&0_u16.to_le_bytes());
        out.extend_from_slice(name_bytes);
        out.extend_from_slice(data);
        central.extend_from_slice(&0x0201_4b50_u32.to_le_bytes());
        central.extend_from_slice(&20_u16.to_le_bytes());
        central.extend_from_slice(&20_u16.to_le_bytes());
        central.extend_from_slice(&0_u16.to_le_bytes());
        central.extend_from_slice(&0_u16.to_le_bytes());
        central.extend_from_slice(&0_u16.to_le_bytes());
        central.extend_from_slice(&0_u16.to_le_bytes());
        central.extend_from_slice(&crc.to_le_bytes());
        central.extend_from_slice(&size.to_le_bytes());
        central.extend_from_slice(&size.to_le_bytes());
        central.extend_from_slice(&name_len.to_le_bytes());
        central.extend_from_slice(&0_u16.to_le_bytes());
        central.extend_from_slice(&0_u16.to_le_bytes());
        central.extend_from_slice(&0_u16.to_le_bytes());
        central.extend_from_slice(&0_u16.to_le_bytes());
        central.extend_from_slice(&0_u32.to_le_bytes());
        central.extend_from_slice(&offset.to_le_bytes());
        central.extend_from_slice(name_bytes);
    }
    let central_offset: u32 = out
        .len()
        .try_into()
        .map_err(|_| "MELX container too large")?;
    let central_size: u32 = central
        .len()
        .try_into()
        .map_err(|_| "MELX container too large")?;
    let count: u16 = entries
        .len()
        .try_into()
        .map_err(|_| "too many ZIP entries")?;
    out.extend_from_slice(&central);
    out.extend_from_slice(&0x0605_4b50_u32.to_le_bytes());
    out.extend_from_slice(&0_u16.to_le_bytes());
    out.extend_from_slice(&0_u16.to_le_bytes());
    out.extend_from_slice(&count.to_le_bytes());
    out.extend_from_slice(&count.to_le_bytes());
    out.extend_from_slice(&central_size.to_le_bytes());
    out.extend_from_slice(&central_offset.to_le_bytes());
    out.extend_from_slice(&0_u16.to_le_bytes());
    Ok(out)
}
fn read_zip(bytes: &[u8]) -> Result<BTreeMap<String, Vec<u8>>, String> {
    let mut cursor = 0;
    let mut entries = BTreeMap::new();
    loop {
        let sig = read_le_u32(bytes, cursor)?;
        if sig == 0x0201_4b50 {
            break;
        }
        if sig != 0x0403_4b50 {
            return Err("expected ZIP local file header".into());
        }
        let method = read_le_u16(bytes, cursor + 8)?;
        if method != 0 {
            return Err("compressed MELX entries are not supported in v1".into());
        }
        let expected_crc = read_le_u32(bytes, cursor + 14)?;
        let compressed = read_le_u32(bytes, cursor + 18)? as usize;
        let uncompressed = read_le_u32(bytes, cursor + 22)? as usize;
        if compressed != uncompressed {
            return Err("invalid stored ZIP entry sizes".into());
        }
        let name_len = read_le_u16(bytes, cursor + 26)? as usize;
        let extra_len = read_le_u16(bytes, cursor + 28)? as usize;
        let name_start = cursor.checked_add(30).ok_or("ZIP offset overflow")?;
        let name_end = name_start
            .checked_add(name_len)
            .ok_or("ZIP offset overflow")?;
        let data_start = name_end
            .checked_add(extra_len)
            .ok_or("ZIP offset overflow")?;
        let data_end = data_start
            .checked_add(compressed)
            .ok_or("ZIP offset overflow")?;
        let name = std::str::from_utf8(
            bytes
                .get(name_start..name_end)
                .ok_or("truncated ZIP entry name")?,
        )
        .map_err(|_| "ZIP entry name is not UTF-8")?
        .to_string();
        let data = bytes
            .get(data_start..data_end)
            .ok_or("truncated ZIP entry data")?
            .to_vec();
        if crc32(&data) != expected_crc {
            return Err(format!("CRC mismatch for `{name}`"));
        }
        if entries.insert(name.clone(), data).is_some() {
            return Err(format!("duplicate ZIP entry `{name}`"));
        }
        cursor = data_end;
    }
    if !bytes
        .windows(4)
        .any(|window| window == 0x0605_4b50_u32.to_le_bytes())
    {
        return Err("missing ZIP end-of-central-directory record".into());
    }
    Ok(entries)
}
fn read_le_u16(bytes: &[u8], offset: usize) -> Result<u16, String> {
    let end = offset.checked_add(2).ok_or("ZIP offset overflow")?;
    Ok(u16::from_le_bytes(
        bytes
            .get(offset..end)
            .ok_or("truncated ZIP structure")?
            .try_into()
            .expect("length checked"),
    ))
}
fn read_le_u32(bytes: &[u8], offset: usize) -> Result<u32, String> {
    let end = offset.checked_add(4).ok_or("ZIP offset overflow")?;
    Ok(u32::from_le_bytes(
        bytes
            .get(offset..end)
            .ok_or("truncated ZIP structure")?
            .try_into()
            .expect("length checked"),
    ))
}
fn crc32(bytes: &[u8]) -> u32 {
    let mut crc = 0xffff_ffff_u32;
    for byte in bytes {
        crc ^= u32::from(*byte);
        for _ in 0..8 {
            crc = if crc & 1 == 1 {
                (crc >> 1) ^ 0xedb8_8320
            } else {
                crc >> 1
            };
        }
    }
    !crc
}

#[cfg(test)]
mod tests {
    use super::*;

    fn package() -> MelxPackage {
        let source = "tempo 90\nmeter 4/4\nscale D pentatonic\ninstrument Piano\ndynamics ff\ntrack melody on Piano { 1:1/3 [2:2/3 3:1/3] 4:3 }\n";
        let tokens = mel_lexer::lex("roundtrip.mel", source).unwrap();
        let ast = mel_parser::parse("roundtrip.mel", tokens).unwrap();
        let score = mel_semantic::analyze("roundtrip.mel", &ast).unwrap();
        let performance = mel_instrument::realize_project("roundtrip.mel", &score).unwrap();
        MelxPackage::from_compilation("roundtrip", &score, &performance).unwrap()
    }

    fn entries(package: &MelxPackage) -> Vec<(String, Vec<u8>)> {
        vec![
            (
                MANIFEST_ENTRY.into(),
                manifest_json(&package.manifest).into_bytes(),
            ),
            (SCORE_ENTRY.into(), encode_score(&package.score).unwrap()),
            (
                PERFORMANCE_ENTRY.into(),
                encode_performance(&package.performance).unwrap(),
            ),
        ]
    }

    fn package_from(source: &str) -> MelxPackage {
        let tokens = mel_lexer::lex("fixture.mel", source).unwrap();
        let ast = mel_parser::parse("fixture.mel", tokens).unwrap();
        let score = mel_semantic::analyze("fixture.mel", &ast).unwrap();
        let performance = mel_instrument::realize_project("fixture.mel", &score).unwrap();
        MelxPackage::from_compilation("fixture", &score, &performance).unwrap()
    }

    fn first_tone_mut(node: &mut ScoreNode) -> &mut ScoreNode {
        match node {
            ScoreNode::Tone { .. } => node,
            ScoreNode::Sequence(items) | ScoreNode::Parallel(items) => {
                first_tone_mut(items.first_mut().expect("fixture contains a tone"))
            }
            ScoreNode::Rest { .. } => panic!("fixture starts with a rest"),
        }
    }

    fn bytes_with_recomputed_fingerprint(package: &mut MelxPackage) -> Vec<u8> {
        let score = encode_score(&package.score).unwrap();
        package.performance.source_score_fingerprint = stable_score_fingerprint(&score);
        write_zip(&[
            (
                MANIFEST_ENTRY.into(),
                manifest_json(&package.manifest).into_bytes(),
            ),
            (SCORE_ENTRY.into(), score),
            (
                PERFORMANCE_ENTRY.into(),
                encode_performance(&package.performance).unwrap(),
            ),
        ])
        .unwrap()
    }

    #[test]
    fn manifest_and_schema_round_trip_preserve_music() {
        let original = package();
        let json = manifest_json(&original.manifest);
        assert!(json.contains("\"format_version\": 1"));
        assert!(json.contains("\"meter\": \"4/4\""));
        let loaded = MelxPackage::from_bytes(&original.to_bytes().unwrap()).unwrap();
        assert_eq!(loaded, original);
        assert_eq!(original.to_bytes().unwrap(), original.to_bytes().unwrap());
        assert_eq!(loaded.manifest.tempo_bpm, 90);
        assert_eq!(loaded.score.tracks.len(), 1);
        assert!(matches!(
            loaded.score.tracks[0].music,
            ScoreNode::Sequence(_)
        ));
        let ScoreNode::Sequence(items) = &loaded.score.tracks[0].music else {
            unreachable!()
        };
        assert!(matches!(items[1], ScoreNode::Parallel(_)));
        let ScoreNode::Tone {
            pitch,
            duration,
            dynamic,
            ..
        } = &items[0]
        else {
            unreachable!()
        };
        assert!(matches!(pitch, ScorePitch::Relative { step: 1, .. }));
        assert_eq!((duration.numerator, duration.denominator), (1, 3));
        assert_eq!(dynamic, "ff");
        assert_eq!(loaded.performance.tracks[0].instrument.kind, "piano");
        assert!(!loaded.performance.tracks[0].primitives.is_empty());
    }

    #[test]
    fn transforms_are_lowered_before_persistence() {
        let source = "scale C major\ninstrument Piano\nrepeat 2 { { do } |> transpose(P5) }\n";
        let tokens = mel_lexer::lex("transform.mel", source).unwrap();
        let ast = mel_parser::parse("transform.mel", tokens).unwrap();
        let score = mel_semantic::analyze("transform.mel", &ast).unwrap();
        let performance = mel_instrument::realize_project("transform.mel", &score).unwrap();
        let package = MelxPackage::from_compilation("transform", &score, &performance).unwrap();
        let ScoreNode::Sequence(items) = &package.score.tracks[0].music else {
            panic!("repeat was not lowered")
        };
        assert_eq!(items.len(), 2);
        for item in items {
            let ScoreNode::Tone { resolved_pitch, .. } = item else {
                panic!("transpose was not lowered")
            };
            assert_eq!(resolved_pitch.chromatic_index, 67);
        }
    }

    #[test]
    fn corrupt_packages_fail_without_panicking() {
        assert!(
            MelxPackage::from_bytes(b"not a zip")
                .unwrap_err()
                .contains("container")
        );
        let package = package();
        let all = entries(&package);

        let missing_manifest = write_zip(&all[1..]).unwrap();
        assert!(
            MelxPackage::from_bytes(&missing_manifest)
                .unwrap_err()
                .contains("manifest")
        );

        let mut invalid_manifest = all.clone();
        invalid_manifest[0].1 = b"{".to_vec();
        assert!(
            MelxPackage::from_bytes(&write_zip(&invalid_manifest).unwrap())
                .unwrap_err()
                .contains("invalid manifest JSON")
        );

        let mut unknown_format = all.clone();
        unknown_format[0].1 = manifest_json(&package.manifest)
            .replace("\"melx\"", "\"other\"")
            .into_bytes();
        assert!(
            MelxPackage::from_bytes(&write_zip(&unknown_format).unwrap())
                .unwrap_err()
                .contains("unknown format")
        );

        let mut unsupported = all.clone();
        unsupported[0].1 = manifest_json(&package.manifest)
            .replace("\"format_version\": 1", "\"format_version\": 99")
            .into_bytes();
        assert!(
            MelxPackage::from_bytes(&write_zip(&unsupported).unwrap())
                .unwrap_err()
                .contains("unsupported MELX")
        );

        let missing_score = write_zip(&[all[0].clone(), all[2].clone()]).unwrap();
        assert!(
            MelxPackage::from_bytes(&missing_score)
                .unwrap_err()
                .contains("score.bin")
        );
        let missing_performance = write_zip(&all[..2]).unwrap();
        assert!(
            MelxPackage::from_bytes(&missing_performance)
                .unwrap_err()
                .contains("performance.bin")
        );

        let mut corrupt_score = all;
        corrupt_score[1].1[0] = b'X';
        assert!(
            MelxPackage::from_bytes(&write_zip(&corrupt_score).unwrap())
                .unwrap_err()
                .contains("corrupt score")
        );
    }

    #[test]
    fn manifest_derived_summary_mismatches_are_rejected() {
        let package = package();
        let base = entries(&package);
        for (before, after, expected) in [
            ("\"tempo_bpm\": 90", "\"tempo_bpm\": 91", "tempo/meter"),
            ("\"meter\": \"4/4\"", "\"meter\": \"3/4\"", "tempo/meter"),
            ("\"track_count\": 1", "\"track_count\": 2", "track counts"),
            (
                "\"logical_duration\": \"4/1\"",
                "\"logical_duration\": \"5/1\"",
                "logical durations",
            ),
        ] {
            let mut changed = base.clone();
            changed[0].1 = manifest_json(&package.manifest)
                .replace(before, after)
                .into_bytes();
            let error = MelxPackage::from_bytes(&write_zip(&changed).unwrap()).unwrap_err();
            assert!(error.contains(expected), "{error}");
        }
    }

    #[test]
    fn stale_performance_snapshot_is_rejected_by_stable_fingerprint() {
        let score_a = package_from("scale C major\ninstrument Piano\nC4\n");
        let score_b = package_from("scale C major\ninstrument Piano\nD4\n");
        assert_ne!(
            score_a.performance.source_score_fingerprint,
            score_b.performance.source_score_fingerprint
        );
        let mixed = write_zip(&[
            (
                MANIFEST_ENTRY.into(),
                manifest_json(&score_a.manifest).into_bytes(),
            ),
            (SCORE_ENTRY.into(), encode_score(&score_a.score).unwrap()),
            (
                PERFORMANCE_ENTRY.into(),
                encode_performance(&score_b.performance).unwrap(),
            ),
        ])
        .unwrap();
        assert!(
            MelxPackage::from_bytes(&mixed)
                .unwrap_err()
                .contains("performance snapshot does not match executable score")
        );
        assert_eq!(
            stable_score_fingerprint(&encode_score(&score_a.score).unwrap()),
            stable_score_fingerprint(&encode_score(&score_a.score).unwrap())
        );
    }

    #[test]
    fn relative_pitch_cache_and_label_mismatches_are_rejected() {
        let mut cache = package();
        let ScoreNode::Tone { resolved_pitch, .. } =
            first_tone_mut(&mut cache.score.tracks[0].music)
        else {
            unreachable!()
        };
        resolved_pitch.chromatic_index += 1;
        let error =
            MelxPackage::from_bytes(&bytes_with_recomputed_fingerprint(&mut cache)).unwrap_err();
        assert!(error.contains("resolved pitch cache"), "{error}");

        let mut label = package();
        let ScoreNode::Tone {
            pitch: ScorePitch::Relative {
                label: pitch_label, ..
            },
            ..
        } = first_tone_mut(&mut label.score.tracks[0].music)
        else {
            unreachable!()
        };
        *pitch_label = Some("re".into());
        let error =
            MelxPackage::from_bytes(&bytes_with_recomputed_fingerprint(&mut label)).unwrap_err();
        assert!(error.contains("inconsistent with scale step"), "{error}");

        let mut absolute = package_from("instrument Piano\nC4\n");
        let ScoreNode::Tone { resolved_pitch, .. } =
            first_tone_mut(&mut absolute.score.tracks[0].music)
        else {
            unreachable!()
        };
        resolved_pitch.chromatic_index += 1;
        let error =
            MelxPackage::from_bytes(&bytes_with_recomputed_fingerprint(&mut absolute)).unwrap_err();
        assert!(error.contains("absolute pitch intent"), "{error}");
    }

    #[test]
    fn transformed_pitch_is_relative_only_when_scale_can_represent_it() {
        let relative = package_from("scale C major\ninstrument Piano\nplay do |> transpose(P5)\n");
        let ScoreNode::Tone { pitch, .. } = &relative.score.tracks[0].music else {
            unreachable!()
        };
        assert!(
            matches!(pitch, ScorePitch::Relative { step: 5, label: Some(label), .. } if label == "so")
        );

        let chromatic =
            package_from("scale C major\ninstrument Piano\nplay do |> transpose(semi)\n");
        let ScoreNode::Tone {
            pitch,
            resolved_pitch,
            ..
        } = &chromatic.score.tracks[0].music
        else {
            unreachable!()
        };
        assert!(matches!(pitch, ScorePitch::Absolute(_)));
        assert_eq!(resolved_pitch.chromatic_index, 61);
    }
}
