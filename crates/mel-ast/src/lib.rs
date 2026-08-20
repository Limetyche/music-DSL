use mel_core::{Interval, Rational};
use mel_diagnostics::Span;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Program {
    pub items: Vec<Item>,
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Item {
    Tempo {
        bpm: i64,
        span: Span,
    },
    Meter {
        numerator: i64,
        denominator: i64,
        span: Span,
    },
    Scale {
        root: String,
        kind: String,
        span: Span,
    },
    Instrument {
        name: String,
        span: Span,
    },
    Dynamics {
        name: String,
        span: Span,
    },
    Interval {
        name: String,
        value: Interval,
        span: Span,
    },
    Pattern {
        name: String,
        music: MusicExpr,
        span: Span,
    },
    Track {
        name: String,
        instrument: String,
        music: MusicExpr,
        span: Span,
    },
    Play {
        music: MusicExpr,
        span: Span,
    },
    Music(MusicExpr),
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MusicExpr {
    pub kind: MusicExprKind,
    pub duration: Option<Rational>,
    pub span: Span,
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum MusicExprKind {
    Leaf(String),
    Rest,
    Sequence(Vec<MusicExpr>),
    Parallel(Vec<MusicExpr>),
    Group(Box<MusicExpr>),
    Bar(Box<MusicExpr>),
    Repeat {
        times: usize,
        body: Box<MusicExpr>,
    },
    Transform {
        transform: TransformExpr,
        body: Box<MusicExpr>,
    },
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum IntervalExpr {
    Literal(Interval),
    Reference(String),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum TransformExpr {
    Transpose(IntervalExpr),
    Reverse,
    Stretch(Rational),
    Unsupported(String),
}
