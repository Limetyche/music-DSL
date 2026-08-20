# MELX executable music format v1

## Position in the product

- `.mel` is editable source code and the source of truth.
- `.melx` is a compiled, playable, semantically rich music executable.
- `.mid` is an interoperability/export representation.
- `.wav` is an offline PCM render artifact produced from validated Performance.
- `.flac` is not implemented.

MELX is not a second source language and does not embed the original source by
default.

## Container and entries

MELX v1 is a ZIP-compatible container using uncompressed entries and fixed zero
timestamps, so builds are deterministic. It contains:

```text
song.melx
|-- manifest.json
|-- score.bin
`-- performance.bin
```

`score.bin` is authoritative. `manifest.json` is a metadata/index projection,
and `performance.bin` is a realization snapshot. No MIDI or WAV preview is
stored. Both are generated from the validated snapshot when requested. The
store-only ZIP implementation keeps the workspace dependency-free and can be
read by standard ZIP tools.

## Manifest

`manifest.json` contains format/compiler versions, title, tempo, optional meter,
track count, exact duration, instrument requirements, and representation
versions. Large Score or Performance data is not duplicated there.

## Executable Score schema

`score.bin` uses the stable `MSCR` wire schema, version 1. It stores tracks,
instrument bindings, scales and variable-length intervals, canonical
Sequence/Parallel trees, Tone/Rest leaves, ScaleStep/ScaleLabel/absolute pitch
semantics, cached resolved pitches, dynamics, and Rational durations.

Pattern references are resolved. Repeat and transpose nodes are lowered, so a
player does not evaluate DSL operations. The Score schema contains no Piano key
or MIDI field and retains semantics for future re-realization.

## Performance schema

`performance.bin` uses the stable `MPER` wire schema, version 2. It stores the
source Score fingerprint. Every track has a Score track reference, instrument
kind/schema version discriminator, and realizer version. Current
payloads are Piano Tone/Pedal and Silence. Future instruments may add different
payload shapes; pitch, intensity, and positive extent are not universal fields.

Logical onset and extent values use Rational numerator/denominator pairs.
Quantization happens only in an export backend.

## Versioning and compatibility

The Score fingerprint is FNV-1a 64-bit over canonical `score.bin` bytes. It is
stable across platforms and detects accidental stale or mismatched snapshots;
it is explicitly not a cryptographic signature.

Manifest summaries are re-derived and compared with Score. Relative pitch
intent contains a ScaleStep plus canonical ScaleLabel, while resolved Pitch is
a validated cache. Absolute pitch intent must exactly equal its cache.

Container, Score, Performance, and instrument representations are versioned
from v1. Readers reject unsupported versions, unknown formats, missing entries,
invalid references, malformed rationals, corrupt CRCs, and corrupt payloads
with errors rather than panics.

Internal compiler structs are not serialized. Wire encoding is isolated from
the semantic schema, allowing future encoding or schema changes without tying
file compatibility to Rust memory layouts.

## Inspect and limitations

`mel inspect` reports versions, tracks, tempo, meter, scales, instruments,
logical duration, primitive count, and a simplified Score tree.

Version 1 supports built-in Piano performance only. It has no embedded source,
preview MIDI, assets, audio, cover art, or dynamic plugins.
