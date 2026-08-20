# Language implemented in Milestone 1

Declarations use `tempo 120`, `meter 4/4`, `scale C major`,
`instrument Piano`, and `dynamics mf`.

Music is sequential by adjacency. `[do mi so]` is parallel, `{ ... }` groups,
`| ... |` validates a bar, `_` is the canonical Rest, and `:1/2` sets an exact
beat duration. For example, `_` rests for one beat and `_:2` rests for two.
`*` is the Music repeat operator: `theme * 4` is a Sequence containing four
copies of the immutable Music value `theme`.
Relative pitches may be numeric scale steps or labels such as `do`; absolute
pitches include `C4`, `C#4`, and `Db4`. Apostrophes and commas shift relative
labels by octaves.

`pattern name { ... }` and `pattern name = MusicExpression` define immutable
Music values. Pattern references may appear inside other patterns, tracks, and
any Music expression. `play` accepts a Music expression rather than only a
name. Recursive Pattern definitions are rejected.

Music algebra precedence is Primary, Duration, Repeat `*`, Pipeline `|>`, then
adjacent Sequence. `repeat 4 { ... }` is block syntax sugar for the same Repeat
operation as `{ ... } * 4`.

Supported transforms are structural `reverse`, exact logical-time
`stretch(Rational)`, and pitched `transpose(Interval)`. Pipelines execute from
left to right. Source operations are lowered before MELX persistence.

Intervals are a music-domain type. Literals are `semi`, `tone`, `m2`, `M2`,
`m3`, `M3`, `P4`, `P5`, `m6`, `M6`, `m7`, `M7`, and `P8`. A named Interval uses
`interval fifth = P5` and may then be passed to `transpose(fifth)`.

Bar assertions survive Music algebra long enough for validation after
transforms. Stretching a four-beat asserted bar to two beats is an error.

## Product commands

`mel build song.mel` produces `song.melx`. `mel inspect song.melx` describes
the compiled score, and `mel play song.melx` attempts playback through the
current MIDI export path. `mel export song.melx --midi song.mid` exports an
interchange file. `mel run song.mel` compiles in memory and attempts playback
without writing a persistent MELX package.
