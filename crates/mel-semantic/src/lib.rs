use std::collections::HashMap;

use mel_ast::{IntervalExpr, Item, MusicExpr, MusicExprKind, Program, TransformExpr};
use mel_core::{DEFAULT_TEMPO_BPM, Dynamic, Interval, Meter, Pitch, Rational, Scale, ScaleKind};
use mel_diagnostics::{Diagnostic, Span};
use mel_ir::{Music, MusicLeaf, MusicProject, MusicalPitch, StructuralTrack};

pub fn analyze(file: &str, program: &Program) -> Result<MusicProject, Vec<Diagnostic>> {
    Analyzer::new(file).run(program)
}

#[derive(Clone)]
struct PatternDefinition {
    music: MusicExpr,
    span: Span,
}

struct Analyzer<'a> {
    file: &'a str,
    tempo: u32,
    meter: Option<Meter>,
    scale: Option<Scale>,
    instrument: Option<String>,
    dynamic: Dynamic,
    patterns: HashMap<String, PatternDefinition>,
    intervals: HashMap<String, (Interval, Span)>,
    tracks: Vec<StructuralTrack>,
    default_runs: Vec<(Option<Scale>, String, Vec<Music>)>,
    errors: Vec<Diagnostic>,
    generated: usize,
}

impl<'a> Analyzer<'a> {
    fn new(file: &'a str) -> Self {
        Self {
            file,
            tempo: DEFAULT_TEMPO_BPM,
            meter: None,
            scale: None,
            instrument: None,
            dynamic: Dynamic::default(),
            patterns: HashMap::new(),
            intervals: HashMap::new(),
            tracks: Vec::new(),
            default_runs: Vec::new(),
            errors: Vec::new(),
            generated: 0,
        }
    }

    fn run(mut self, program: &Program) -> Result<MusicProject, Vec<Diagnostic>> {
        self.collect_declarations(program);
        self.validate_pattern_definitions();
        for item in &program.items {
            self.process_item(item);
        }
        for (scale, instrument, musics) in std::mem::take(&mut self.default_runs) {
            self.generated += 1;
            let music = sequence(musics);
            self.validate_canonical_music(&music, scale.as_ref());
            self.tracks.push(StructuralTrack {
                name: format!("main{}", self.generated),
                instrument,
                scale,
                music,
            });
        }
        if self.errors.is_empty() {
            Ok(MusicProject {
                tempo_bpm: self.tempo,
                meter: self.meter,
                tracks: self.tracks,
            })
        } else {
            Err(self.errors)
        }
    }

    fn collect_declarations(&mut self, program: &Program) {
        for item in &program.items {
            match item {
                Item::Pattern { name, music, span } => {
                    if self.patterns.contains_key(name) {
                        self.err(*span, format!("duplicate pattern `{name}`"));
                    } else if self.intervals.contains_key(name) {
                        self.err(
                            *span,
                            format!("domain name `{name}` is already an interval"),
                        );
                    } else {
                        self.patterns.insert(
                            name.clone(),
                            PatternDefinition {
                                music: music.clone(),
                                span: *span,
                            },
                        );
                    }
                }
                Item::Interval { name, value, span } => {
                    if self.intervals.contains_key(name) {
                        self.err(*span, format!("duplicate interval `{name}`"));
                    } else if self.patterns.contains_key(name) {
                        self.err(*span, format!("domain name `{name}` is already a pattern"));
                    } else {
                        self.intervals.insert(name.clone(), (*value, *span));
                    }
                }
                _ => {}
            }
        }
    }

    fn validate_pattern_definitions(&mut self) {
        let names: Vec<_> = self.patterns.keys().cloned().collect();
        let mut states = HashMap::<String, u8>::new();
        for name in &names {
            self.visit_pattern(name, &mut states, &mut Vec::new());
        }
        for name in names {
            if let Some(definition) = self.patterns.get(&name).cloned() {
                self.validate_symbols(&definition.music);
            }
        }
    }

    fn visit_pattern(
        &mut self,
        name: &str,
        states: &mut HashMap<String, u8>,
        stack: &mut Vec<String>,
    ) {
        if states.get(name) == Some(&2) {
            return;
        }
        if states.get(name) == Some(&1) {
            let start = stack.iter().position(|item| item == name).unwrap_or(0);
            let mut cycle = stack[start..].to_vec();
            cycle.push(name.to_string());
            let span = self
                .patterns
                .get(name)
                .map_or(Span::default(), |definition| definition.span);
            self.err(
                span,
                format!("cyclic pattern definition: {}", cycle.join(" -> ")),
            );
            return;
        }
        states.insert(name.to_string(), 1);
        stack.push(name.to_string());
        if let Some(definition) = self.patterns.get(name).cloned() {
            let mut references = Vec::new();
            collect_pattern_references(&definition.music, &self.patterns, &mut references);
            for reference in references {
                self.visit_pattern(&reference, states, stack);
            }
        }
        stack.pop();
        states.insert(name.to_string(), 2);
    }

    fn validate_symbols(&mut self, expr: &MusicExpr) {
        match &expr.kind {
            MusicExprKind::Leaf(text) => {
                if self.intervals.contains_key(text) {
                    self.err(
                        expr.span,
                        format!("interval `{text}` cannot be used as Music"),
                    );
                } else if !self.patterns.contains_key(text) && !looks_like_pitch_expression(text) {
                    self.err(expr.span, format!("undefined pattern `{text}`"));
                }
            }
            MusicExprKind::Sequence(items) | MusicExprKind::Parallel(items) => {
                for item in items {
                    self.validate_symbols(item);
                }
            }
            MusicExprKind::Group(body)
            | MusicExprKind::Bar(body)
            | MusicExprKind::Repeat { body, .. }
            | MusicExprKind::Transform { body, .. } => self.validate_symbols(body),
            MusicExprKind::Rest => {}
        }
    }

    fn process_item(&mut self, item: &Item) {
        match item {
            Item::Tempo { bpm, span } => {
                if *bpm <= 0 || *bpm > u32::MAX as i64 {
                    self.err(*span, "tempo must be positive");
                } else {
                    self.tempo = *bpm as u32;
                }
            }
            Item::Meter {
                numerator,
                denominator,
                span,
            } => {
                if *numerator <= 0 || *denominator <= 0 {
                    self.err(*span, "invalid meter; both values must be positive");
                } else {
                    self.meter = Meter::new(*numerator as u32, *denominator as u32).ok();
                }
            }
            Item::Scale { root, kind, span } => {
                match ScaleKind::parse(kind).and_then(|kind| Scale::new(root, kind)) {
                    Ok(scale) => self.scale = Some(scale),
                    Err(message) => self.err(*span, message),
                }
            }
            Item::Instrument { name, .. } => self.instrument = Some(name.clone()),
            Item::Dynamics { name, span } => match Dynamic::parse(name) {
                Ok(dynamic) => self.dynamic = dynamic,
                Err(message) => self.err(*span, message),
            },
            Item::Pattern { .. } | Item::Interval { .. } => {}
            Item::Track {
                name,
                instrument,
                music,
                ..
            } => {
                let scale = self.scale.clone();
                if let Some(music) = self.resolve_expr(music, scale.as_ref(), &mut Vec::new()) {
                    self.validate_canonical_music(&music, scale.as_ref());
                    self.tracks.push(StructuralTrack {
                        name: name.clone(),
                        instrument: instrument.clone(),
                        scale,
                        music,
                    });
                }
            }
            Item::Play { music, span } => {
                let Some(instrument) = self.instrument.clone() else {
                    self.err(*span, "play without resolvable instrument");
                    return;
                };
                let scale = self.scale.clone();
                if let Some(music) = self.resolve_expr(music, scale.as_ref(), &mut Vec::new()) {
                    self.push_default(scale, instrument, music);
                }
            }
            Item::Music(expr) => {
                let Some(instrument) = self.instrument.clone() else {
                    self.err(expr.span, "music has no resolvable instrument");
                    return;
                };
                let scale = self.scale.clone();
                if let Some(music) = self.resolve_expr(expr, scale.as_ref(), &mut Vec::new()) {
                    self.push_default(scale, instrument, music);
                }
            }
        }
    }

    fn resolve_expr(
        &mut self,
        expr: &MusicExpr,
        scale: Option<&Scale>,
        stack: &mut Vec<String>,
    ) -> Option<Music> {
        let duration = expr.duration.unwrap_or(Rational::ONE);
        if !duration.is_positive() {
            self.err(expr.span, "duration must be greater than zero");
            return None;
        }
        match &expr.kind {
            MusicExprKind::Leaf(text) => {
                if self.patterns.contains_key(text) {
                    return self.resolve_pattern(text, scale, stack);
                }
                if self.intervals.contains_key(text) {
                    self.err(
                        expr.span,
                        format!("interval `{text}` cannot be used as Music"),
                    );
                    return None;
                }
                self.lower_tone(text, duration, expr.span)
            }
            MusicExprKind::Rest => Some(Music::Leaf {
                leaf: MusicLeaf::Rest { duration },
                span: expr.span,
            }),
            MusicExprKind::Sequence(items) => {
                self.resolve_many(items, scale, stack).map(Music::Sequence)
            }
            MusicExprKind::Parallel(items) => {
                let mut music = Music::Parallel(self.resolve_many(items, scale, stack)?);
                if let Some(duration) = expr.duration {
                    music = set_parallel_duration(music, duration);
                }
                Some(music)
            }
            MusicExprKind::Group(body) => self.resolve_expr(body, scale, stack),
            MusicExprKind::Bar(body) => {
                let music = self.resolve_expr(body, scale, stack)?;
                if let Some(meter) = self.meter {
                    Some(Music::Bar {
                        music: Box::new(music),
                        expected: meter.beats(),
                        span: expr.span,
                    })
                } else {
                    Some(music)
                }
            }
            MusicExprKind::Repeat { times, body } => {
                let music = self.resolve_expr(body, scale, stack)?;
                Some(Music::Sequence(
                    (0..*times).map(|_| music.clone()).collect(),
                ))
            }
            MusicExprKind::Transform { transform, body } => {
                let music = self.resolve_expr(body, scale, stack)?;
                match transform {
                    TransformExpr::Transpose(interval) => {
                        if !music.has_pitch_semantics() {
                            self.err(expr.span, "transpose requires pitch semantics");
                            return None;
                        }
                        let interval = self.resolve_interval(interval, expr.span)?;
                        transpose_music(music, interval.semitones, scale)
                            .map_err(|message| self.err(expr.span, message))
                            .ok()
                    }
                    TransformExpr::Reverse => Some(reverse_music(music)),
                    TransformExpr::Stretch(factor) => {
                        if !factor.is_positive() {
                            self.err(expr.span, "stretch factor must be positive");
                            None
                        } else {
                            Some(stretch_music(music, *factor))
                        }
                    }
                    TransformExpr::Unsupported(name) => {
                        self.err(expr.span, format!("unsupported transform `{name}`"));
                        None
                    }
                }
            }
        }
    }

    fn resolve_pattern(
        &mut self,
        name: &str,
        scale: Option<&Scale>,
        stack: &mut Vec<String>,
    ) -> Option<Music> {
        if let Some(start) = stack.iter().position(|item| item == name) {
            let mut cycle = stack[start..].to_vec();
            cycle.push(name.to_string());
            let span = self
                .patterns
                .get(name)
                .map_or(Span::default(), |definition| definition.span);
            self.err(
                span,
                format!("cyclic pattern definition: {}", cycle.join(" -> ")),
            );
            return None;
        }
        let definition = self.patterns.get(name).cloned()?;
        stack.push(name.to_string());
        let result = self.resolve_expr(&definition.music, scale, stack);
        stack.pop();
        result
    }

    fn resolve_interval(&mut self, expr: &IntervalExpr, span: Span) -> Option<Interval> {
        match expr {
            IntervalExpr::Literal(interval) => Some(*interval),
            IntervalExpr::Reference(name) => {
                self.intervals.get(name).map(|item| item.0).or_else(|| {
                    self.err(span, format!("undefined interval `{name}`"));
                    None
                })
            }
        }
    }

    fn lower_tone(&mut self, text: &str, duration: Rational, span: Span) -> Option<Music> {
        let pitch = if let Ok(step) = text.parse::<usize>() {
            MusicalPitch::ScaleStep {
                step,
                octave_shift: 0,
            }
        } else if looks_absolute(text) {
            match Pitch::parse(text) {
                Ok(pitch) => MusicalPitch::Absolute(pitch),
                Err(message) => {
                    self.err(span, message);
                    return None;
                }
            }
        } else if is_scale_label(&split_label(text).0) {
            let (label, octave_shift) = split_label(text);
            MusicalPitch::ScaleLabel {
                label,
                octave_shift,
            }
        } else {
            self.err(span, format!("undefined pattern `{text}`"));
            return None;
        };
        Some(Music::Leaf {
            leaf: MusicLeaf::Tone {
                pitch,
                duration,
                dynamic: self.dynamic,
            },
            span,
        })
    }

    fn resolve_many(
        &mut self,
        items: &[MusicExpr],
        scale: Option<&Scale>,
        stack: &mut Vec<String>,
    ) -> Option<Vec<Music>> {
        let mut result = Vec::new();
        for item in items {
            result.push(self.resolve_expr(item, scale, stack)?);
        }
        Some(result)
    }

    fn validate_canonical_music(&mut self, music: &Music, scale: Option<&Scale>) {
        match music {
            Music::Leaf {
                leaf: MusicLeaf::Tone { pitch, .. },
                span,
            } => {
                if let Err(message) = resolve_pitch(pitch, scale) {
                    self.err(*span, message);
                }
            }
            Music::Leaf { .. } => {}
            Music::Sequence(items) | Music::Parallel(items) => {
                for item in items {
                    self.validate_canonical_music(item, scale);
                }
            }
            Music::Bar {
                music,
                expected,
                span,
            } => {
                self.validate_canonical_music(music, scale);
                let actual = music.duration();
                if actual != *expected {
                    self.err(
                        *span,
                        format!(
                            "bar requires {expected} beats but contains {actual} after transforms"
                        ),
                    );
                }
            }
            Music::Transform { .. } => self.err(
                Span::default(),
                "internal error: unlowered transform in canonical Music",
            ),
        }
    }

    fn push_default(&mut self, scale: Option<Scale>, instrument: String, music: Music) {
        if let Some((last_scale, last_instrument, musics)) = self.default_runs.last_mut()
            && *last_scale == scale
            && *last_instrument == instrument
        {
            musics.push(music);
            return;
        }
        self.default_runs.push((scale, instrument, vec![music]));
    }

    fn err(&mut self, span: Span, message: impl Into<String>) {
        self.errors.push(Diagnostic::new(self.file, span, message));
    }
}

fn collect_pattern_references(
    expr: &MusicExpr,
    patterns: &HashMap<String, PatternDefinition>,
    output: &mut Vec<String>,
) {
    match &expr.kind {
        MusicExprKind::Leaf(text) if patterns.contains_key(text) => output.push(text.clone()),
        MusicExprKind::Sequence(items) | MusicExprKind::Parallel(items) => {
            for item in items {
                collect_pattern_references(item, patterns, output);
            }
        }
        MusicExprKind::Group(body)
        | MusicExprKind::Bar(body)
        | MusicExprKind::Repeat { body, .. }
        | MusicExprKind::Transform { body, .. } => {
            collect_pattern_references(body, patterns, output)
        }
        _ => {}
    }
}

fn sequence(mut items: Vec<Music>) -> Music {
    if items.len() == 1 {
        items.remove(0)
    } else {
        Music::Sequence(items)
    }
}
fn looks_absolute(text: &str) -> bool {
    text.as_bytes()
        .first()
        .is_some_and(|b| matches!(b.to_ascii_uppercase(), b'A'..=b'G'))
        && text.chars().any(|c| c.is_ascii_digit())
}
fn looks_like_pitch_expression(text: &str) -> bool {
    text.parse::<usize>().is_ok() || looks_absolute(text) || is_scale_label(&split_label(text).0)
}
fn is_scale_label(text: &str) -> bool {
    matches!(
        text,
        "do" | "di" | "re" | "me" | "mi" | "fa" | "fi" | "so" | "le" | "la" | "te" | "si"
    )
}
fn split_label(text: &str) -> (String, i8) {
    let mut end = text.len();
    let mut shift = 0;
    for (index, c) in text.char_indices().rev() {
        if c == '\'' {
            shift += 1;
            end = index
        } else if c == ',' {
            shift -= 1;
            end = index
        } else {
            break;
        }
    }
    (text[..end].to_string(), shift)
}

fn resolve_pitch(pitch: &MusicalPitch, scale: Option<&Scale>) -> Result<Pitch, String> {
    match pitch {
        MusicalPitch::Absolute(pitch) => Ok(*pitch),
        MusicalPitch::ScaleStep { step, octave_shift } => scale
            .ok_or("relative pitch requires a scale context")?
            .resolve_step(*step, *octave_shift),
        MusicalPitch::ScaleLabel {
            label,
            octave_shift,
        } => {
            let scale = scale.ok_or("scale label requires a scale context")?;
            scale.resolve_step(scale.step_for_label(label)?, *octave_shift)
        }
    }
}

fn transpose_music(music: Music, semitones: i16, scale: Option<&Scale>) -> Result<Music, String> {
    match music {
        Music::Leaf {
            leaf:
                MusicLeaf::Tone {
                    pitch,
                    duration,
                    dynamic,
                },
            span,
        } => {
            let was_relative = !matches!(pitch, MusicalPitch::Absolute(_));
            let mut resolved = resolve_pitch(&pitch, scale)?;
            resolved.chromatic_index = resolved
                .chromatic_index
                .checked_add(semitones)
                .ok_or("transposed pitch overflow")?;
            let pitch = if was_relative {
                scale
                    .and_then(|scale| scale.canonical_relative(resolved))
                    .map_or(
                        MusicalPitch::Absolute(resolved),
                        |(_, octave_shift, label)| MusicalPitch::ScaleLabel {
                            label: label.into(),
                            octave_shift,
                        },
                    )
            } else {
                MusicalPitch::Absolute(resolved)
            };
            Ok(Music::Leaf {
                leaf: MusicLeaf::Tone {
                    pitch,
                    duration,
                    dynamic,
                },
                span,
            })
        }
        Music::Leaf { .. } => Ok(music),
        Music::Sequence(items) => Ok(Music::Sequence(
            items
                .into_iter()
                .map(|item| transpose_music(item, semitones, scale))
                .collect::<Result<_, _>>()?,
        )),
        Music::Parallel(items) => Ok(Music::Parallel(
            items
                .into_iter()
                .map(|item| transpose_music(item, semitones, scale))
                .collect::<Result<_, _>>()?,
        )),
        Music::Bar {
            music,
            expected,
            span,
        } => Ok(Music::Bar {
            music: Box::new(transpose_music(*music, semitones, scale)?),
            expected,
            span,
        }),
        Music::Transform { .. } => Err("internal error: nested unlowered transform".into()),
    }
}

fn reverse_music(music: Music) -> Music {
    match music {
        Music::Sequence(items) => {
            Music::Sequence(items.into_iter().rev().map(reverse_music).collect())
        }
        Music::Parallel(items) => Music::Parallel(items.into_iter().map(reverse_music).collect()),
        Music::Bar {
            music,
            expected,
            span,
        } => Music::Bar {
            music: Box::new(reverse_music(*music)),
            expected,
            span,
        },
        other => other,
    }
}

fn stretch_music(music: Music, factor: Rational) -> Music {
    match music {
        Music::Leaf {
            leaf:
                MusicLeaf::Tone {
                    pitch,
                    duration,
                    dynamic,
                },
            span,
        } => Music::Leaf {
            leaf: MusicLeaf::Tone {
                pitch,
                duration: duration * factor,
                dynamic,
            },
            span,
        },
        Music::Leaf {
            leaf: MusicLeaf::Rest { duration },
            span,
        } => Music::Leaf {
            leaf: MusicLeaf::Rest {
                duration: duration * factor,
            },
            span,
        },
        Music::Sequence(items) => Music::Sequence(
            items
                .into_iter()
                .map(|item| stretch_music(item, factor))
                .collect(),
        ),
        Music::Parallel(items) => Music::Parallel(
            items
                .into_iter()
                .map(|item| stretch_music(item, factor))
                .collect(),
        ),
        Music::Bar {
            music,
            expected,
            span,
        } => Music::Bar {
            music: Box::new(stretch_music(*music, factor)),
            expected,
            span,
        },
        Music::Transform { .. } => music,
    }
}

fn set_parallel_duration(music: Music, duration: Rational) -> Music {
    match music {
        Music::Parallel(items) => Music::Parallel(
            items
                .into_iter()
                .map(|item| set_leaf_duration(item, duration))
                .collect(),
        ),
        other => set_leaf_duration(other, duration),
    }
}
fn set_leaf_duration(music: Music, duration: Rational) -> Music {
    match music {
        Music::Leaf {
            leaf: MusicLeaf::Tone { pitch, dynamic, .. },
            span,
        } => Music::Leaf {
            leaf: MusicLeaf::Tone {
                pitch,
                duration,
                dynamic,
            },
            span,
        },
        Music::Leaf {
            leaf: MusicLeaf::Rest { .. },
            span,
        } => Music::Leaf {
            leaf: MusicLeaf::Rest { duration },
            span,
        },
        other => other,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn compile(source: &str) -> Result<MusicProject, Vec<Diagnostic>> {
        let tokens = mel_lexer::lex("test", source).unwrap();
        let ast = mel_parser::parse("test", tokens).unwrap();
        analyze("test", &ast)
    }
    #[test]
    fn valid_and_invalid_meter() {
        assert!(compile("meter 4/4\nscale C major\ninstrument Piano\n| do re mi fa |\n").is_ok());
        let errors =
            compile("meter 4/4\nscale C major\ninstrument Piano\n| do re mi |\n").unwrap_err();
        assert!(errors[0].message.contains("requires 4 beats"));
    }
    #[test]
    fn pentatonic_label_and_step_are_distinct() {
        let project = compile("scale D pentatonic\ninstrument Piano\n| 1 2 3 4 |\n").unwrap();
        assert_eq!(
            project.tracks[0]
                .scale
                .as_ref()
                .unwrap()
                .step_for_label("so")
                .unwrap(),
            4
        );
    }
    #[test]
    fn pattern_cycle_is_safe() {
        let errors = compile("pattern A = B\npattern B = A\n").unwrap_err();
        assert!(
            errors
                .iter()
                .any(|error| error.message.contains("A -> B -> A")
                    || error.message.contains("B -> A -> B"))
        );
    }
    #[test]
    fn direct_pattern_cycle_is_safe() {
        let errors = compile("pattern A { A }\n").unwrap_err();
        assert!(errors.iter().any(|error| error.message.contains("A -> A")));
    }
    #[test]
    fn stretch_revalidates_bar() {
        let errors=compile("meter 4/4\nscale C major\ninstrument Piano\npattern A { | do re mi fa | }\nplay A |> stretch(1/2)\n").unwrap_err();
        assert!(
            errors
                .iter()
                .any(|error| error.message.contains("after transforms"))
        );
    }
}
