//! Deterministic offline audio rendering from realized Performance IR.

use std::f64::consts::TAU;
use std::path::Path;

use mel_core::Rational;
use mel_instrument::{
    PerformancePrimitive, PerformanceProject, PianoPrimitive, ScheduledPrimitive,
};

pub const DEFAULT_SAMPLE_RATE: u32 = 44_100;
pub const DEFAULT_CHANNELS: u16 = 1;
const MAX_SAMPLE_RATE: u32 = 384_000;
const MASTER_GAIN: f64 = 0.24;
const ATTACK_SECONDS: f64 = 0.008;
const DECAY_SECONDS: f64 = 0.080;
const SUSTAIN_LEVEL: f64 = 0.68;
const RELEASE_SECONDS: f64 = 0.120;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct RenderConfig {
    pub sample_rate: u32,
    pub channels: u16,
}

impl Default for RenderConfig {
    fn default() -> Self {
        Self {
            sample_rate: DEFAULT_SAMPLE_RATE,
            channels: DEFAULT_CHANNELS,
        }
    }
}

impl RenderConfig {
    pub fn validate(self) -> Result<(), String> {
        if self.sample_rate == 0 || self.sample_rate > MAX_SAMPLE_RATE {
            return Err(format!("invalid sample rate {}", self.sample_rate));
        }
        if !matches!(self.channels, 1 | 2) {
            return Err(format!(
                "invalid channel count {}; only mono or stereo is supported",
                self.channels
            ));
        }
        Ok(())
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct AudioBuffer {
    pub sample_rate: u32,
    pub channels: u16,
    /// Interleaved normalized PCM samples in the range normally expected to be -1.0..=1.0.
    pub samples: Vec<f32>,
}

impl AudioBuffer {
    pub fn new(sample_rate: u32, channels: u16, frame_count: usize) -> Result<Self, String> {
        RenderConfig {
            sample_rate,
            channels,
        }
        .validate()?;
        let sample_count = frame_count
            .checked_mul(usize::from(channels))
            .ok_or("audio buffer is too large")?;
        Ok(Self {
            sample_rate,
            channels,
            samples: vec![0.0; sample_count],
        })
    }

    #[must_use]
    pub fn frame_count(&self) -> usize {
        self.samples.len() / usize::from(self.channels)
    }

    #[must_use]
    pub fn duration_seconds(&self) -> f64 {
        self.frame_count() as f64 / f64::from(self.sample_rate)
    }
}

pub trait AudioRenderer {
    fn render(
        &self,
        performance: &PerformanceProject,
        config: RenderConfig,
    ) -> Result<AudioBuffer, String>;
}

#[derive(Clone, Copy, Debug, Default)]
pub struct PianoAudioRenderer;

impl AudioRenderer for PianoAudioRenderer {
    fn render(
        &self,
        performance: &PerformanceProject,
        config: RenderConfig,
    ) -> Result<AudioBuffer, String> {
        config.validate()?;
        if performance.tempo_bpm == 0 {
            return Err("performance tempo must be positive".into());
        }
        if performance.tracks.is_empty() {
            return Err("cannot render an empty performance".into());
        }
        for track in &performance.tracks {
            if !track.instrument.eq_ignore_ascii_case("Piano") {
                return Err(format!(
                    "unsupported audio instrument `{}` on track `{}`",
                    track.instrument, track.name
                ));
            }
        }

        let timeline = mel_instrument::lower_timeline(performance);
        let mut audible = false;
        let mut end = Rational::ZERO;
        for track in &timeline.tracks {
            for event in &track.events {
                validate_event(event)?;
                let duration = primitive_duration(&event.primitive);
                end = end.max(event.start + duration);
                audible |= matches!(
                    event.primitive,
                    PerformancePrimitive::Piano(PianoPrimitive::Tone { .. })
                );
            }
        }
        if !audible {
            return Err("performance contains no audible primitives".into());
        }

        let frames = beat_to_frame(end, performance.tempo_bpm, config.sample_rate)?;
        let mut output = AudioBuffer::new(config.sample_rate, config.channels, frames)?;
        for track in &timeline.tracks {
            for event in &track.events {
                if let PerformancePrimitive::Piano(PianoPrimitive::Tone {
                    key,
                    duration,
                    velocity,
                }) = event.primitive
                {
                    render_tone(
                        &mut output,
                        event.start,
                        duration,
                        key.chromatic_index(),
                        velocity,
                        performance.tempo_bpm,
                    )?;
                }
            }
        }
        Ok(output)
    }
}

fn validate_event(event: &ScheduledPrimitive) -> Result<(), String> {
    if event.start < Rational::ZERO {
        return Err("performance primitive onset cannot be negative".into());
    }
    match event.primitive {
        PerformancePrimitive::Piano(PianoPrimitive::Tone {
            key,
            duration,
            velocity,
        }) => {
            if !(21..=108).contains(&key.chromatic_index()) {
                return Err("invalid PianoTone key".into());
            }
            if !duration.is_positive() {
                return Err("invalid PianoTone duration".into());
            }
            if !(1..=127).contains(&velocity) {
                return Err("invalid PianoTone velocity".into());
            }
        }
        PerformancePrimitive::Silence { duration } => {
            if !duration.is_positive() {
                return Err("invalid silence duration".into());
            }
        }
        PerformancePrimitive::Piano(PianoPrimitive::PedalDown | PianoPrimitive::PedalUp) => {}
    }
    Ok(())
}

fn primitive_duration(primitive: &PerformancePrimitive) -> Rational {
    match primitive {
        PerformancePrimitive::Piano(PianoPrimitive::Tone { duration, .. })
        | PerformancePrimitive::Silence { duration } => *duration,
        PerformancePrimitive::Piano(PianoPrimitive::PedalDown | PianoPrimitive::PedalUp) => {
            Rational::ZERO
        }
    }
}

fn render_tone(
    output: &mut AudioBuffer,
    start: Rational,
    duration: Rational,
    chromatic_index: u8,
    velocity: u8,
    tempo_bpm: u32,
) -> Result<(), String> {
    let start_frame = beat_to_frame(start, tempo_bpm, output.sample_rate)?;
    let end_frame = beat_to_frame(start + duration, tempo_bpm, output.sample_rate)?;
    let note_frames = end_frame.saturating_sub(start_frame);
    if note_frames == 0 {
        return Err("PianoTone is shorter than one output sample".into());
    }
    let frequency = frequency_hz(chromatic_index)?;
    let gain = velocity_gain(velocity);
    let channels = usize::from(output.channels);
    let note_seconds = note_frames as f64 / f64::from(output.sample_rate);
    for frame in 0..note_frames {
        let time = frame as f64 / f64::from(output.sample_rate);
        let envelope = adsr(time, note_seconds);
        let oscillator = (TAU * frequency * time).sin();
        let sample = (oscillator * envelope * gain) as f32;
        let base = (start_frame + frame) * channels;
        for channel in 0..channels {
            output.samples[base + channel] += sample;
        }
    }
    Ok(())
}

fn adsr(time: f64, duration: f64) -> f64 {
    let attack = ATTACK_SECONDS.min(duration * 0.2).max(f64::EPSILON);
    let decay_end = (attack + DECAY_SECONDS).min(duration * 0.5).max(attack);
    let release_start = (duration - RELEASE_SECONDS.min(duration * 0.25)).max(decay_end);
    if time < attack {
        time / attack
    } else if time < decay_end && decay_end > attack {
        1.0 - (1.0 - SUSTAIN_LEVEL) * ((time - attack) / (decay_end - attack))
    } else if time < release_start {
        SUSTAIN_LEVEL
    } else if duration > release_start {
        SUSTAIN_LEVEL * ((duration - time) / (duration - release_start)).clamp(0.0, 1.0)
    } else {
        0.0
    }
}

#[must_use]
pub fn velocity_gain(velocity: u8) -> f64 {
    let normalized = f64::from(velocity.min(127)) / 127.0;
    normalized.powf(1.5) * MASTER_GAIN
}

pub fn frequency_hz(chromatic_index: u8) -> Result<f64, String> {
    if !(21..=108).contains(&chromatic_index) {
        return Err(format!("unsupported Piano pitch {chromatic_index}"));
    }
    Ok(440.0 * 2.0_f64.powf((f64::from(chromatic_index) - 69.0) / 12.0))
}

pub fn beat_to_frame(
    position: Rational,
    tempo_bpm: u32,
    sample_rate: u32,
) -> Result<usize, String> {
    if position < Rational::ZERO {
        return Err("logical time cannot be negative".into());
    }
    if tempo_bpm == 0 || sample_rate == 0 {
        return Err("tempo and sample rate must be positive".into());
    }
    let numerator = i128::from(position.numerator())
        .checked_mul(i128::from(sample_rate))
        .and_then(|value| value.checked_mul(60))
        .ok_or("sample position overflow")?;
    let denominator = i128::from(position.denominator())
        .checked_mul(i128::from(tempo_bpm))
        .ok_or("sample position overflow")?;
    let rounded = numerator
        .checked_add(denominator / 2)
        .ok_or("sample position overflow")?
        / denominator;
    usize::try_from(rounded).map_err(|_| "sample position is too large".into())
}

pub fn encode_wav(buffer: &AudioBuffer) -> Result<Vec<u8>, String> {
    RenderConfig {
        sample_rate: buffer.sample_rate,
        channels: buffer.channels,
    }
    .validate()?;
    if !buffer
        .samples
        .len()
        .is_multiple_of(usize::from(buffer.channels))
    {
        return Err("audio samples are not aligned to channel frames".into());
    }
    let data_size = buffer
        .samples
        .len()
        .checked_mul(2)
        .and_then(|size| u32::try_from(size).ok())
        .ok_or("WAV data exceeds the PCM container limit")?;
    let riff_size = 36_u32
        .checked_add(data_size)
        .ok_or("WAV RIFF size overflow")?;
    let byte_rate = buffer
        .sample_rate
        .checked_mul(u32::from(buffer.channels))
        .and_then(|value| value.checked_mul(2))
        .ok_or("WAV byte rate overflow")?;
    let block_align = buffer
        .channels
        .checked_mul(2)
        .ok_or("WAV block alignment overflow")?;
    let capacity = usize::try_from(riff_size)
        .map_err(|_| "WAV is too large")?
        .checked_add(8)
        .ok_or("WAV is too large")?;
    let mut bytes = Vec::with_capacity(capacity);
    bytes.extend_from_slice(b"RIFF");
    bytes.extend_from_slice(&riff_size.to_le_bytes());
    bytes.extend_from_slice(b"WAVEfmt ");
    bytes.extend_from_slice(&16_u32.to_le_bytes());
    bytes.extend_from_slice(&1_u16.to_le_bytes());
    bytes.extend_from_slice(&buffer.channels.to_le_bytes());
    bytes.extend_from_slice(&buffer.sample_rate.to_le_bytes());
    bytes.extend_from_slice(&byte_rate.to_le_bytes());
    bytes.extend_from_slice(&block_align.to_le_bytes());
    bytes.extend_from_slice(&16_u16.to_le_bytes());
    bytes.extend_from_slice(b"data");
    bytes.extend_from_slice(&data_size.to_le_bytes());
    for sample in &buffer.samples {
        let pcm = (sample.clamp(-1.0, 1.0) * f32::from(i16::MAX)).round() as i16;
        bytes.extend_from_slice(&pcm.to_le_bytes());
    }
    Ok(bytes)
}

pub fn write_wav(path: &Path, buffer: &AudioBuffer) -> Result<(), String> {
    let bytes = encode_wav(buffer)?;
    std::fs::write(path, bytes).map_err(|error| format!("{}: {error}", path.display()))
}

#[cfg(test)]
mod tests {
    use super::*;
    use mel_instrument::{PerformanceMusic, PerformanceTrack, PianoKey, PianoPrimitive};

    fn tone(key: u8, duration: Rational, velocity: u8) -> PerformanceMusic {
        PerformanceMusic::Primitive(PerformancePrimitive::Piano(PianoPrimitive::Tone {
            key: PianoKey(key),
            duration,
            velocity,
        }))
    }

    fn performance(music: PerformanceMusic) -> PerformanceProject {
        PerformanceProject {
            tempo_bpm: 120,
            tracks: vec![PerformanceTrack {
                name: "piano".into(),
                instrument: "Piano".into(),
                music,
            }],
        }
    }

    #[test]
    fn audio_buffer_allocates_interleaved_channels() {
        let buffer = AudioBuffer::new(44_100, 2, 100).unwrap();
        assert_eq!(buffer.samples.len(), 200);
        assert_eq!(buffer.frame_count(), 100);
    }

    #[test]
    fn invalid_config_is_rejected() {
        assert!(AudioBuffer::new(0, 1, 1).is_err());
        assert!(AudioBuffer::new(44_100, 3, 1).is_err());
    }

    #[test]
    fn pitch_frequency_uses_equal_temperament() {
        assert!((frequency_hz(69).unwrap() - 440.0).abs() < f64::EPSILON);
        assert!((frequency_hz(60).unwrap() - 261.625_565).abs() < 0.001);
    }

    #[test]
    fn rational_timing_is_quantized_from_absolute_positions() {
        assert_eq!(beat_to_frame(Rational::ZERO, 120, 44_100).unwrap(), 0);
        assert_eq!(beat_to_frame(Rational::ONE, 120, 44_100).unwrap(), 22_050);
        assert_eq!(
            beat_to_frame(Rational::new(2, 1).unwrap(), 120, 44_100).unwrap(),
            44_100
        );
    }

    #[test]
    fn single_note_has_exact_logical_extent() {
        let rendered = PianoAudioRenderer
            .render(
                &performance(tone(40, Rational::ONE, 80)),
                RenderConfig::default(),
            )
            .unwrap();
        assert_eq!(rendered.frame_count(), 22_050);
        assert!(rendered.samples.iter().any(|sample| *sample != 0.0));
    }

    #[test]
    fn sequence_and_parallel_preserve_timing() {
        let sequence = PerformanceMusic::Sequence(vec![
            tone(40, Rational::ONE, 80),
            tone(42, Rational::ONE, 80),
            tone(44, Rational::ONE, 80),
        ]);
        let rendered = PianoAudioRenderer
            .render(&performance(sequence), RenderConfig::default())
            .unwrap();
        assert_eq!(rendered.frame_count(), 66_150);

        let chord = PerformanceMusic::Parallel(vec![
            tone(40, Rational::new(2, 1).unwrap(), 80),
            tone(44, Rational::new(2, 1).unwrap(), 80),
            tone(47, Rational::new(2, 1).unwrap(), 80),
        ]);
        let rendered = PianoAudioRenderer
            .render(&performance(chord), RenderConfig::default())
            .unwrap();
        assert_eq!(rendered.frame_count(), 44_100);
        assert!(
            rendered
                .samples
                .iter()
                .filter(|sample| **sample != 0.0)
                .count()
                > 1_000
        );
    }

    #[test]
    fn dynamics_change_pcm_amplitude() {
        let quiet = PianoAudioRenderer
            .render(
                &performance(tone(40, Rational::ONE, 32)),
                RenderConfig::default(),
            )
            .unwrap();
        let loud = PianoAudioRenderer
            .render(
                &performance(tone(40, Rational::ONE, 116)),
                RenderConfig::default(),
            )
            .unwrap();
        let peak = |buffer: &AudioBuffer| {
            buffer
                .samples
                .iter()
                .copied()
                .map(f32::abs)
                .fold(0.0, f32::max)
        };
        assert!(peak(&loud) > peak(&quiet) * 2.0);
    }

    #[test]
    fn multiple_tracks_are_summed_into_one_buffer() {
        let project = PerformanceProject {
            tempo_bpm: 120,
            tracks: vec![
                PerformanceTrack {
                    name: "a".into(),
                    instrument: "Piano".into(),
                    music: tone(40, Rational::ONE, 80),
                },
                PerformanceTrack {
                    name: "b".into(),
                    instrument: "Piano".into(),
                    music: tone(47, Rational::ONE, 80),
                },
            ],
        };
        let rendered = PianoAudioRenderer
            .render(&project, RenderConfig::default())
            .unwrap();
        assert_eq!(rendered.frame_count(), 22_050);
    }

    #[test]
    fn wav_has_pcm_riff_format_and_data_chunks() {
        let rendered = PianoAudioRenderer
            .render(
                &performance(tone(40, Rational::ONE, 80)),
                RenderConfig::default(),
            )
            .unwrap();
        let wav = encode_wav(&rendered).unwrap();
        assert_eq!(&wav[0..4], b"RIFF");
        assert_eq!(&wav[8..12], b"WAVE");
        assert_eq!(&wav[12..16], b"fmt ");
        assert_eq!(&wav[36..40], b"data");
        assert_eq!(wav.len(), 44 + rendered.samples.len() * 2);
    }

    #[test]
    fn empty_and_invalid_performances_return_errors() {
        let empty = PerformanceProject {
            tempo_bpm: 120,
            tracks: Vec::new(),
        };
        assert!(
            PianoAudioRenderer
                .render(&empty, RenderConfig::default())
                .is_err()
        );
        let invalid = performance(tone(0, Rational::ONE, 0));
        assert!(
            PianoAudioRenderer
                .render(&invalid, RenderConfig::default())
                .is_err()
        );
        let mut unsupported = performance(tone(40, Rational::ONE, 80));
        unsupported.tracks[0].instrument = "Guitar".into();
        assert!(
            PianoAudioRenderer
                .render(&unsupported, RenderConfig::default())
                .is_err()
        );
    }

    #[test]
    fn rendering_is_byte_deterministic() {
        let project = performance(tone(40, Rational::ONE, 80));
        let first = PianoAudioRenderer
            .render(&project, RenderConfig::default())
            .unwrap();
        let second = PianoAudioRenderer
            .render(&project, RenderConfig::default())
            .unwrap();
        assert_eq!(encode_wav(&first).unwrap(), encode_wav(&second).unwrap());
    }
}
