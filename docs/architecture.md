# Architecture

The compiler and product boundaries are:

```text
                 Source .mel
                     |
                     v
                    AST
                     |
                     v
            Music Structural IR
                     |
             Transform Lowering
                     |
                     v
          Canonical Executable Score
                     |
                     v
          Instrument Realization
                     |
                     v
             Performance IR
                     |
             +-------+--------+
             |       |        |
          MELX save  |     Audio renderer
             |       |        |
             |    Timeline    v
             |       |    AudioBuffer
             |       v        |
             |   MIDI backend v
             v       v       .wav
           .melx    .mid
```

A MELX package saves both the canonical Executable Score and realized
Performance. `score.bin` is the sole musical semantic authority. The Score
retains `Sequence`, `Parallel`, scales, relative pitch
meanings, dynamics, exact logical durations, tracks, and instrument bindings.
Source-only pattern symbols and transforms are resolved before persistence.
`manifest.json` is metadata plus a verified derived index. `performance.bin` is
an instrument realization snapshot bound to the canonical Score fingerprint.

```text
                    score.bin
                  AUTHORITATIVE
                   /         \
             derive           realize
                v                v
          manifest.json   performance.bin
             INDEX           SNAPSHOT
```

`mel-ir` contains musical intent only. It has no dependency on
`mel-instrument`, `mel-melx`, or `mel-midi`. A realizer receives a complete
`StructuralTrack`, so future realizers may inspect phrases and choose several
primitives jointly.

`mel-melx` depends on the musical and performance layers but never on the MIDI
or audio backends or CLI. `mel-midi` and `mel-audio` are parallel backends.
`mel-audio` consumes a complete `PerformanceProject`, internally derives a
Timeline, and produces an `AudioBuffer` before WAV encoding. It has no source,
parser, semantic, MELX, or MIDI dependency. Logical score time remains an exact
`Rational` until each backend performs its final quantization.

WAV and MIDI files are render/export artifacts. Neither is stored in MELX or
participates in its authority model.

`MusicLeaf::Tone` and `MusicLeaf::Rest` are only the structural leaf variants
implemented today. They are not a permanently closed model of musical theory;
future milestones may add gesture, unpitched, or control leaves without making
them universal instrument primitives.
