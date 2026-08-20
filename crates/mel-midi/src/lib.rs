use mel_core::Rational;
use mel_instrument::{PerformancePrimitive, PianoPrimitive, Timeline};

const BASE_PPQ: u32 = 480;

pub fn encode(timeline: &Timeline) -> Result<Vec<u8>, String> {
    let ppq = choose_ppq(timeline)?;
    let track_count = timeline
        .tracks
        .len()
        .checked_add(1)
        .ok_or("too many tracks")?;
    let track_count: u16 = track_count.try_into().map_err(|_| "too many MIDI tracks")?;
    let mut out = Vec::new();
    out.extend_from_slice(b"MThd");
    out.extend_from_slice(&6_u32.to_be_bytes());
    out.extend_from_slice(&1_u16.to_be_bytes());
    out.extend_from_slice(&track_count.to_be_bytes());
    out.extend_from_slice(&(ppq as u16).to_be_bytes());
    let micros = 60_000_000_u32 / timeline.tempo_bpm;
    let mut conductor = vec![
        0x00,
        0xff,
        0x51,
        0x03,
        (micros >> 16) as u8,
        (micros >> 8) as u8,
        micros as u8,
        0x00,
        0xff,
        0x2f,
        0x00,
    ];
    write_track(&mut out, &conductor);
    for track in &timeline.tracks {
        let mut events = Vec::<RawEvent>::new();
        for scheduled in &track.events {
            if let PerformancePrimitive::Piano(PianoPrimitive::Tone {
                key,
                duration,
                velocity,
            }) = &scheduled.primitive
            {
                let start = to_tick(scheduled.start, ppq)?;
                let end = to_tick(scheduled.start + *duration, ppq)?;
                events.push(RawEvent {
                    tick: start,
                    order: 1,
                    data: vec![0x90, key.chromatic_index(), *velocity],
                });
                events.push(RawEvent {
                    tick: end,
                    order: 0,
                    data: vec![0x80, key.chromatic_index(), 0],
                });
            }
        }
        events.sort_by_key(|e| (e.tick, e.order));
        let mut body = vec![0x00, 0xc0, 0x00];
        let mut previous = 0;
        for event in events {
            write_vlq(event.tick - previous, &mut body);
            body.extend_from_slice(&event.data);
            previous = event.tick;
        }
        body.extend_from_slice(&[0x00, 0xff, 0x2f, 0x00]);
        write_track(&mut out, &body);
    }
    conductor.clear();
    Ok(out)
}

struct RawEvent {
    tick: u32,
    order: u8,
    data: Vec<u8>,
}
fn write_track(out: &mut Vec<u8>, body: &[u8]) {
    out.extend_from_slice(b"MTrk");
    out.extend_from_slice(&(body.len() as u32).to_be_bytes());
    out.extend_from_slice(body);
}
fn write_vlq(mut value: u32, out: &mut Vec<u8>) {
    let mut buffer = [0_u8; 5];
    let mut i = 4;
    buffer[i] = (value & 0x7f) as u8;
    while {
        value >>= 7;
        value != 0
    } {
        i -= 1;
        buffer[i] = ((value & 0x7f) as u8) | 0x80;
    }
    out.extend_from_slice(&buffer[i..]);
}
fn to_tick(time: Rational, ppq: u32) -> Result<u32, String> {
    let value = i128::from(time.numerator()) * i128::from(ppq);
    let den = i128::from(time.denominator());
    if value % den != 0 {
        return Err(format!(
            "logical time {time} cannot be represented exactly at PPQ {ppq}"
        ));
    }
    u32::try_from(value / den).map_err(|_| "MIDI timeline exceeds supported tick range".into())
}
fn choose_ppq(timeline: &Timeline) -> Result<u32, String> {
    let mut ppq = BASE_PPQ;
    for track in &timeline.tracks {
        for event in &track.events {
            ppq = lcm(ppq, event.start.denominator() as u32);
            let duration = match &event.primitive {
                PerformancePrimitive::Piano(PianoPrimitive::Tone { duration, .. })
                | PerformancePrimitive::Silence { duration } => *duration,
                PerformancePrimitive::Piano(
                    PianoPrimitive::PedalDown | PianoPrimitive::PedalUp,
                ) => Rational::ZERO,
            };
            ppq = lcm(ppq, duration.denominator() as u32);
            if ppq > 32767 {
                return Err("score denominators require a MIDI PPQ above 32767".into());
            }
        }
    }
    Ok(ppq)
}
const fn gcd(mut a: u32, mut b: u32) -> u32 {
    while b != 0 {
        let r = a % b;
        a = b;
        b = r;
    }
    a
}
fn lcm(a: u32, b: u32) -> u32 {
    a / gcd(a, b) * b
}

#[cfg(test)]
mod tests {
    use super::*;
    use mel_instrument::{PianoKey, ScheduledPrimitive, TimelineTrack};
    #[test]
    fn valid_midi_contains_tempo_notes_and_two_tracks() {
        let timeline = Timeline {
            tempo_bpm: 120,
            tracks: vec![TimelineTrack {
                name: "piano".into(),
                events: vec![ScheduledPrimitive {
                    start: Rational::ZERO,
                    primitive: PerformancePrimitive::Piano(PianoPrimitive::Tone {
                        key: PianoKey(40),
                        duration: Rational::ONE,
                        velocity: 80,
                    }),
                }],
            }],
        };
        let bytes = encode(&timeline).unwrap();
        assert_eq!(&bytes[..4], b"MThd");
        assert_eq!(u16::from_be_bytes([bytes[10], bytes[11]]), 2);
        assert!(bytes.windows(3).any(|w| w == [0xff, 0x51, 0x03]));
        assert!(bytes.contains(&0x90));
        assert!(bytes.len() > 40);
    }
}
