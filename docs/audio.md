# Offline audio backend

The `mel-audio` crate is an offline backend with one responsibility:

```text
PerformanceProject
        |
        v
PianoAudioRenderer
        |
        v
   AudioBuffer
        |
        v
16-bit PCM WAV encoder
```

It does not read source, interpret Score semantics, realize instruments, or
depend on MELX or MIDI. The CLI first loads or compiles a MELX representation,
validates its Performance snapshot, and then passes reconstructed Performance
IR to the renderer. Therefore source and MELX inputs use the same rendering
pipeline.

## Renderer v1

The first Piano renderer uses a sine oscillator and a fixed ADSR envelope. MIDI
style Piano velocity is converted to amplitude by one centralized nonlinear
gain function. It is intended to verify pitch, timing, dynamics, duration, and
polyphonic summation; it is not intended to emulate an acoustic piano.

Default output is mono, 44.1 kHz, 16-bit PCM. The buffer abstraction supports
mono or center-panned stereo. MP3, FLAC, realtime playback, effects, samples,
mixing controls, and user-facing synthesis parameters are outside this
milestone.

## Timing

Primitive onset and extent remain exact Rational beat values. Each absolute
start and end position is converted directly to a sample frame using tempo and
sample rate, with one final nearest-frame rounding. Note durations are never
converted to floating-point seconds and accumulated.

## CLI

```text
mel render song.melx --wav song.wav
mel render song.mel --wav song.wav
```

The output WAV is a render artifact. It is never added to the MELX container and
does not alter Score, Manifest, Performance, or the Score fingerprint.
