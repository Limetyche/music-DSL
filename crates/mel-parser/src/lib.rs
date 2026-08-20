use mel_ast::{IntervalExpr, Item, MusicExpr, MusicExprKind, Program, TransformExpr};
use mel_core::{Interval, Rational};
use mel_diagnostics::{Diagnostic, Span};
use mel_lexer::{Token, TokenKind};

pub fn parse(file: &str, tokens: Vec<Token>) -> Result<Program, Vec<Diagnostic>> {
    Parser {
        file,
        tokens,
        cursor: 0,
    }
    .program()
    .map_err(|error| vec![error])
}

struct Parser<'a> {
    file: &'a str,
    tokens: Vec<Token>,
    cursor: usize,
}

impl Parser<'_> {
    fn program(&mut self) -> Result<Program, Diagnostic> {
        let mut items = Vec::new();
        while !self.at(&TokenKind::Eof) {
            self.skip_newlines();
            if self.at(&TokenKind::Eof) {
                break;
            }
            items.push(self.item()?);
        }
        Ok(Program { items })
    }

    fn item(&mut self) -> Result<Item, Diagnostic> {
        let keyword = self.atom_text().map(str::to_owned);
        match keyword.as_deref() {
            Some("tempo") => {
                let span = self.bump().span;
                let (text, _) = self.expect_atom("tempo value")?;
                let bpm = text
                    .parse()
                    .map_err(|_| self.error(span, "tempo must be an integer"))?;
                self.consume_line_end()?;
                Ok(Item::Tempo { bpm, span })
            }
            Some("meter") => {
                let span = self.bump().span;
                let (text, _) = self.expect_atom("meter such as 4/4")?;
                let (a, b) = text.split_once('/').ok_or_else(|| {
                    self.error(span, "invalid meter; expected numerator/denominator")
                })?;
                let numerator = a
                    .parse()
                    .map_err(|_| self.error(span, "invalid meter numerator"))?;
                let denominator = b
                    .parse()
                    .map_err(|_| self.error(span, "invalid meter denominator"))?;
                self.consume_line_end()?;
                Ok(Item::Meter {
                    numerator,
                    denominator,
                    span,
                })
            }
            Some("scale") => {
                let span = self.bump().span;
                let (root, _) = self.expect_atom("scale root")?;
                let (kind, _) = self.expect_atom("scale kind")?;
                self.consume_line_end()?;
                Ok(Item::Scale { root, kind, span })
            }
            Some("instrument") => {
                let span = self.bump().span;
                let (name, _) = self.expect_atom("instrument name")?;
                self.consume_line_end()?;
                Ok(Item::Instrument { name, span })
            }
            Some("dynamics" | "dynamic") => {
                let span = self.bump().span;
                let (name, _) = self.expect_atom("dynamic marking")?;
                self.consume_line_end()?;
                Ok(Item::Dynamics { name, span })
            }
            Some("interval") => {
                let span = self.bump().span;
                let (name, _) = self.expect_atom("interval name")?;
                self.expect(TokenKind::Equals, "`=` after interval name")?;
                let (literal, literal_span) = self.expect_atom("interval literal")?;
                let value = Interval::parse(&literal)
                    .map_err(|message| self.error(literal_span, message))?;
                self.consume_line_end()?;
                Ok(Item::Interval { name, value, span })
            }
            Some("pattern") => {
                let span = self.bump().span;
                let (name, _) = self.expect_atom("pattern name")?;
                let music = if self.at(&TokenKind::LBrace) {
                    self.bump();
                    let music = self.sequence(Stop::RBrace, false)?;
                    self.expect(TokenKind::RBrace, "`}` after pattern")?;
                    music
                } else {
                    self.expect(TokenKind::Equals, "`=` or `{` after pattern name")?;
                    self.skip_newlines();
                    let music = self.music_expr()?;
                    self.consume_line_end()?;
                    music
                };
                Ok(Item::Pattern { name, music, span })
            }
            Some("track") => {
                let span = self.bump().span;
                let (name, _) = self.expect_atom("track name")?;
                self.expect_atom_value("on")?;
                let (instrument, _) = self.expect_atom("instrument name")?;
                self.expect(TokenKind::LBrace, "`{` after track instrument")?;
                let music = self.sequence(Stop::RBrace, false)?;
                self.expect(TokenKind::RBrace, "`}` after track")?;
                Ok(Item::Track {
                    name,
                    instrument,
                    music,
                    span,
                })
            }
            Some("play") => {
                let span = self.bump().span;
                let music = self.sequence(Stop::Line, true)?;
                Ok(Item::Play { music, span })
            }
            _ => Ok(Item::Music(self.sequence(Stop::Line, true)?)),
        }
    }

    fn sequence(&mut self, stop: Stop, newline_stops: bool) -> Result<MusicExpr, Diagnostic> {
        let start = self.current().span;
        let mut items = Vec::new();
        loop {
            if self.should_stop(stop) || self.at(&TokenKind::Eof) {
                break;
            }
            if self.at(&TokenKind::Newline) {
                if newline_stops && !items.is_empty() {
                    break;
                }
                self.bump();
                continue;
            }
            items.push(self.music_expr()?);
        }
        if items.is_empty() {
            return Err(self.error(self.current().span, "expected music expression"));
        }
        let end = items.last().map_or(start, |m| m.span);
        if items.len() == 1 {
            Ok(items.remove(0))
        } else {
            Ok(MusicExpr {
                kind: MusicExprKind::Sequence(items),
                duration: None,
                span: merge(start, end),
            })
        }
    }

    fn music_expr(&mut self) -> Result<MusicExpr, Diagnostic> {
        let token = self.current().clone();
        let mut expr = match token.kind {
            TokenKind::Atom(ref word) if word == "repeat" => {
                self.bump();
                let (count, count_span) = self.expect_atom("repeat count")?;
                let times = count.parse::<i64>().map_err(|_| {
                    self.error(count_span, "repeat count must be a positive integer")
                })?;
                if times <= 0 {
                    return Err(self.error(count_span, "repeat count must be positive"));
                }
                self.expect(TokenKind::LBrace, "`{` after repeat count")?;
                let body = self.sequence(Stop::RBrace, false)?;
                let end = self
                    .expect(TokenKind::RBrace, "`}` after repeat body")?
                    .span;
                MusicExpr {
                    kind: MusicExprKind::Repeat {
                        times: times as usize,
                        body: Box::new(body),
                    },
                    duration: None,
                    span: merge(token.span, end),
                }
            }
            TokenKind::Atom(word) => {
                self.bump();
                MusicExpr {
                    kind: MusicExprKind::Leaf(word),
                    duration: None,
                    span: token.span,
                }
            }
            TokenKind::Underscore => {
                self.bump();
                MusicExpr {
                    kind: MusicExprKind::Rest,
                    duration: None,
                    span: token.span,
                }
            }
            TokenKind::LBracket => {
                self.bump();
                let body = self.sequence(Stop::RBracket, false)?;
                let end = self
                    .expect(TokenKind::RBracket, "`]` after parallel music")?
                    .span;
                let children = match body.kind {
                    MusicExprKind::Sequence(v) => v,
                    other => vec![MusicExpr {
                        kind: other,
                        duration: body.duration,
                        span: body.span,
                    }],
                };
                MusicExpr {
                    kind: MusicExprKind::Parallel(children),
                    duration: None,
                    span: merge(token.span, end),
                }
            }
            TokenKind::LBrace => {
                self.bump();
                let body = self.sequence(Stop::RBrace, false)?;
                let end = self.expect(TokenKind::RBrace, "`}` after group")?.span;
                MusicExpr {
                    kind: MusicExprKind::Group(Box::new(body)),
                    duration: None,
                    span: merge(token.span, end),
                }
            }
            TokenKind::Bar => {
                self.bump();
                let body = self.sequence(Stop::Bar, false)?;
                let end = self.expect(TokenKind::Bar, "closing `|` for bar")?.span;
                MusicExpr {
                    kind: MusicExprKind::Bar(Box::new(body)),
                    duration: None,
                    span: merge(token.span, end),
                }
            }
            TokenKind::PipeGreater => {
                return Err(self.error(
                    token.span,
                    "unsupported transform; milestone 1 supports `repeat N { ... }`",
                ));
            }
            _ => return Err(self.error(token.span, "expected music expression")),
        };
        if self.at(&TokenKind::Colon) {
            self.bump();
            let (text, span) = self.expect_atom("duration")?;
            let duration = Rational::parse(&text).map_err(|message| self.error(span, message))?;
            expr.duration = Some(duration);
            expr.span = merge(expr.span, span);
        }
        while self.at(&TokenKind::Star) {
            self.bump();
            let (count, count_span) = self.expect_atom("positive repeat multiplier")?;
            let times = count.parse::<i64>().map_err(|_| {
                self.error(count_span, "repeat multiplier must be a positive integer")
            })?;
            if times <= 0 {
                return Err(self.error(count_span, "repeat multiplier must be positive"));
            }
            let start = expr.span;
            expr = MusicExpr {
                kind: MusicExprKind::Repeat {
                    times: times as usize,
                    body: Box::new(expr),
                },
                duration: None,
                span: merge(start, count_span),
            };
        }
        while let Some(newline_count) = self.pipeline_offset() {
            for _ in 0..newline_count {
                self.bump();
            }
            self.bump();
            let (name, name_span) = self.expect_atom("transform name")?;
            let (transform, end) = match name.as_str() {
                "reverse" => (TransformExpr::Reverse, name_span),
                "transpose" => {
                    self.expect(TokenKind::LParen, "`(` after transpose")?;
                    let (argument, argument_span) = self.expect_atom("Interval argument")?;
                    let interval = Interval::parse(&argument)
                        .map(IntervalExpr::Literal)
                        .unwrap_or_else(|_| IntervalExpr::Reference(argument));
                    let end = self
                        .expect(TokenKind::RParen, "`)` after transpose argument")?
                        .span;
                    let _ = argument_span;
                    (TransformExpr::Transpose(interval), end)
                }
                "stretch" => {
                    self.expect(TokenKind::LParen, "`(` after stretch")?;
                    let (argument, argument_span) = self.expect_atom("Rational stretch factor")?;
                    let factor = Rational::parse(&argument)
                        .map_err(|message| self.error(argument_span, message))?;
                    let end = self
                        .expect(TokenKind::RParen, "`)` after stretch argument")?
                        .span;
                    (TransformExpr::Stretch(factor), end)
                }
                _ => {
                    if self.at(&TokenKind::LParen) {
                        self.bump();
                        self.expect_atom("transform argument")?;
                        let end = self
                            .expect(TokenKind::RParen, "`)` after transform argument")?
                            .span;
                        (TransformExpr::Unsupported(name), end)
                    } else {
                        (TransformExpr::Unsupported(name), name_span)
                    }
                }
            };
            let start = expr.span;
            expr = MusicExpr {
                kind: MusicExprKind::Transform {
                    transform,
                    body: Box::new(expr),
                },
                duration: None,
                span: merge(start, end),
            };
        }
        Ok(expr)
    }

    fn pipeline_offset(&self) -> Option<usize> {
        let mut offset = 0;
        while matches!(
            self.tokens
                .get(self.cursor + offset)
                .map(|token| &token.kind),
            Some(TokenKind::Newline)
        ) {
            offset += 1;
        }
        matches!(
            self.tokens
                .get(self.cursor + offset)
                .map(|token| &token.kind),
            Some(TokenKind::PipeGreater)
        )
        .then_some(offset)
    }

    fn consume_line_end(&mut self) -> Result<(), Diagnostic> {
        if self.at(&TokenKind::Newline) {
            self.bump();
            Ok(())
        } else if self.at(&TokenKind::Eof) {
            Ok(())
        } else {
            Err(self.error(self.current().span, "unexpected token after declaration"))
        }
    }
    fn expect_atom_value(&mut self, value: &str) -> Result<(), Diagnostic> {
        let (text, span) = self.expect_atom(value)?;
        if text == value {
            Ok(())
        } else {
            Err(self.error(span, format!("expected `{value}`")))
        }
    }
    fn expect_atom(&mut self, expected: &str) -> Result<(String, Span), Diagnostic> {
        let token = self.current().clone();
        if let TokenKind::Atom(text) = token.kind {
            self.bump();
            Ok((text, token.span))
        } else {
            Err(self.error(token.span, format!("expected {expected}")))
        }
    }
    fn expect(&mut self, kind: TokenKind, message: &str) -> Result<Token, Diagnostic> {
        if self.at(&kind) {
            Ok(self.bump().clone())
        } else {
            Err(self.error(self.current().span, format!("expected {message}")))
        }
    }
    fn should_stop(&self, stop: Stop) -> bool {
        matches!(
            (stop, &self.current().kind),
            (Stop::RBrace, TokenKind::RBrace)
                | (Stop::RBracket, TokenKind::RBracket)
                | (Stop::Bar, TokenKind::Bar)
                | (Stop::Line, TokenKind::Newline)
        )
    }
    fn atom_text(&self) -> Option<&str> {
        if let TokenKind::Atom(s) = &self.current().kind {
            Some(s)
        } else {
            None
        }
    }
    fn skip_newlines(&mut self) {
        while self.at(&TokenKind::Newline) {
            self.bump();
        }
    }
    fn at(&self, kind: &TokenKind) -> bool {
        std::mem::discriminant(&self.current().kind) == std::mem::discriminant(kind)
    }
    fn current(&self) -> &Token {
        &self.tokens[self.cursor]
    }
    fn bump(&mut self) -> &Token {
        let i = self.cursor;
        self.cursor = (self.cursor + 1).min(self.tokens.len() - 1);
        &self.tokens[i]
    }
    fn error(&self, span: Span, message: impl Into<String>) -> Diagnostic {
        Diagnostic::new(self.file, span, message)
    }
}

#[derive(Clone, Copy)]
enum Stop {
    RBrace,
    RBracket,
    Bar,
    Line,
}
fn merge(a: Span, b: Span) -> Span {
    Span::new(a.start, b.end, a.line, a.column)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn parses_parallel_and_duration() {
        let t = mel_lexer::lex("x", "[do mi so]:2\n").unwrap();
        let p = parse("x", t).unwrap();
        let Item::Music(m) = &p.items[0] else {
            panic!()
        };
        assert!(matches!(m.kind, MusicExprKind::Parallel(_)));
        assert_eq!(m.duration, Some(Rational::new(2, 1).unwrap()));
    }
    #[test]
    fn parses_typed_interval_and_pattern_expression() {
        let tokens = mel_lexer::lex(
            "x",
            "interval fifth = P5\npattern answer = theme * 2 |> transpose(fifth) |> reverse\n",
        )
        .unwrap();
        let program = parse("x", tokens).unwrap();
        assert!(matches!(program.items[0], Item::Interval { .. }));
        let Item::Pattern { music, .. } = &program.items[1] else {
            panic!()
        };
        assert!(matches!(music.kind, MusicExprKind::Transform { .. }));
    }
}
