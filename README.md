# mel

`mel` is a small, structure-first music language with its own executable format.
Its product pipeline is:

```text
Source .mel -> AST -> Music Structural IR -> canonical Executable Score
            -> Instrument Realization -> Performance IR -> .melx
                                                        -> Timeline -> MIDI export
                                                        -> AudioBuffer -> WAV render
```

Build and try it with:

```text
cargo run -p mel-cli -- check examples/scale.mel
cargo run -p mel-cli -- build examples/scale.mel
cargo run -p mel-cli -- inspect examples/scale.melx
cargo run -p mel-cli -- export examples/scale.melx --midi examples/scale.mid
cargo run -p mel-cli -- render examples/scale.melx --wav examples/scale.wav
```

Music values support immutable Pattern composition, `Music * integer`, named
Intervals, and left-to-right transpose/reverse/stretch pipelines. See
`examples/music_algebra.mel` and `examples/ode_to_joy.mel`.

The offline audio backend renders validated Performance IR to deterministic
44.1 kHz, 16-bit PCM WAV. It is a small architecture-validation synthesizer,
not a sampled piano. See `docs/audio.md` and `examples/render_test.mel`.
