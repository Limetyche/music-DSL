use mel_diagnostics::{Diagnostic, Span};

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum TokenKind {
    Atom(String),
    LBrace,
    RBrace,
    LBracket,
    RBracket,
    LParen,
    RParen,
    Bar,
    Colon,
    Underscore,
    PipeGreater,
    Star,
    Equals,
    Newline,
    Eof,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Token {
    pub kind: TokenKind,
    pub span: Span,
}

pub fn lex(file: &str, source: &str) -> Result<Vec<Token>, Vec<Diagnostic>> {
    let mut tokens = Vec::new();
    let mut errors = Vec::new();
    let mut i = 0;
    let mut line = 1;
    let mut col = 1;
    let bytes = source.as_bytes();
    while i < bytes.len() {
        let start = i;
        let sl = line;
        let sc = col;
        match bytes[i] {
            b' ' | b'\t' | b'\r' => {
                i += 1;
                col += 1;
            }
            b'\n' => {
                tokens.push(Token {
                    kind: TokenKind::Newline,
                    span: Span::new(i, i + 1, line, col),
                });
                i += 1;
                line += 1;
                col = 1;
            }
            b'/' if bytes.get(i + 1) == Some(&b'/') => {
                while i < bytes.len() && bytes[i] != b'\n' {
                    i += 1;
                    col += 1;
                }
            }
            b'{' | b'}' | b'[' | b']' | b'(' | b')' | b':' | b'_' | b'*' | b'=' => {
                let kind = match bytes[i] {
                    b'{' => TokenKind::LBrace,
                    b'}' => TokenKind::RBrace,
                    b'[' => TokenKind::LBracket,
                    b']' => TokenKind::RBracket,
                    b'(' => TokenKind::LParen,
                    b')' => TokenKind::RParen,
                    b':' => TokenKind::Colon,
                    b'*' => TokenKind::Star,
                    b'=' => TokenKind::Equals,
                    _ => TokenKind::Underscore,
                };
                i += 1;
                col += 1;
                tokens.push(Token {
                    kind,
                    span: Span::new(start, i, sl, sc),
                });
            }
            b'|' if bytes.get(i + 1) == Some(&b'>') => {
                i += 2;
                col += 2;
                tokens.push(Token {
                    kind: TokenKind::PipeGreater,
                    span: Span::new(start, i, sl, sc),
                });
            }
            b'|' => {
                i += 1;
                col += 1;
                tokens.push(Token {
                    kind: TokenKind::Bar,
                    span: Span::new(start, i, sl, sc),
                });
            }
            b if is_atom_byte(b) => {
                while i < bytes.len() && is_atom_byte(bytes[i]) {
                    i += 1;
                    col += 1;
                }
                let text = source[start..i].to_string();
                tokens.push(Token {
                    kind: TokenKind::Atom(text),
                    span: Span::new(start, i, sl, sc),
                });
            }
            _ => {
                let ch = source[i..].chars().next().unwrap();
                let len = ch.len_utf8();
                errors.push(Diagnostic::new(
                    file,
                    Span::new(i, i + len, line, col),
                    format!("invalid token `{ch}`"),
                ));
                i += len;
                col += 1;
            }
        }
    }
    tokens.push(Token {
        kind: TokenKind::Eof,
        span: Span::new(i, i, line, col),
    });
    if errors.is_empty() {
        Ok(tokens)
    } else {
        Err(errors)
    }
}

const fn is_atom_byte(b: u8) -> bool {
    b.is_ascii_alphanumeric() || matches!(b, b'#' | b'\'' | b',' | b'/' | b'-' | b'.' | b'_')
}
