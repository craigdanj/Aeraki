//! Renders a short phrase on every instrument and every factory preset to
//! WAV files, for listening without a host:
//! `cargo run --release --example demo` → target/demo/*.wav

use aeraki::Aeraki;
use ichos::params::{Param, Params};
use ichos::prelude::*;
use std::io::Write;

const SR: f64 = 48_000.0;

/// A folk-like phrase in D: slurred runs, tongued repeats and a long note to
/// hear the vibrato bloom. (key, start beat, length in beats, velocity)
const PHRASE: [(u8, f32, f32, f32); 15] = [
    (62, 0.0, 1.0, 0.70),
    (64, 1.0, 0.5, 0.65),
    (66, 1.5, 0.5, 0.70),
    (69, 2.0, 1.5, 0.85),
    (71, 3.5, 0.5, 0.70),
    (69, 4.0, 0.45, 0.70),
    (69, 4.5, 0.45, 0.60),
    (66, 5.0, 1.0, 0.75),
    (64, 6.0, 0.5, 0.65),
    (62, 6.5, 0.5, 0.60),
    (64, 7.0, 1.0, 0.70),
    (66, 8.0, 0.5, 0.75),
    (69, 8.5, 0.5, 0.80),
    (74, 9.0, 3.0, 0.90),
    (62, 12.5, 2.5, 0.55),
];
const BEAT: f64 = 0.42;

fn render(synth: &mut Aeraki, transpose: i32, legato: bool) -> Vec<Vec<f32>> {
    let mut events = Vec::new();
    for (i, (key, start, len, vel)) in PHRASE.iter().copied().enumerate() {
        let repeated = PHRASE.get(i + 1).is_some_and(|next| next.0 == key);
        let key = (key as i32 + transpose) as u8;
        let t0 = (start as f64 * BEAT * SR) as u32;
        // slurred notes overlap the next a little; a repeated note can't
        // overlap itself, so it's tongued
        let len = if legato && !repeated {
            len as f64 + 0.08
        } else {
            len as f64 * 0.92
        };
        let t1 = t0 + (len * BEAT * SR) as u32;
        events.push(Event::new(t0, EventKind::NoteOn { channel: 0, key, velocity: vel, note_id: -1 }));
        events.push(Event::new(t1, EventKind::NoteOff { channel: 0, key, velocity: 0.0, note_id: -1 }));
    }
    events.sort_by_key(|e| e.time);
    ichos::render(synth, SR, 256, (17.0 * BEAT * SR) as usize, &events)
}

fn write_wav(path: &std::path::Path, channels: &[Vec<f32>]) {
    let frames = channels[0].len();
    let mut data = Vec::with_capacity(frames * 4);
    for i in 0..frames {
        for ch in channels {
            let s = (ch[i].clamp(-1.0, 1.0) * 32_767.0) as i16;
            data.extend_from_slice(&s.to_le_bytes());
        }
    }
    let mut f = std::fs::File::create(path).expect("create wav");
    let ch = channels.len() as u16;
    let rate = SR as u32;
    let mut header = Vec::new();
    header.extend_from_slice(b"RIFF");
    header.extend_from_slice(&(36 + data.len() as u32).to_le_bytes());
    header.extend_from_slice(b"WAVEfmt ");
    header.extend_from_slice(&16u32.to_le_bytes());
    header.extend_from_slice(&1u16.to_le_bytes());
    header.extend_from_slice(&ch.to_le_bytes());
    header.extend_from_slice(&rate.to_le_bytes());
    header.extend_from_slice(&(rate * ch as u32 * 2).to_le_bytes());
    header.extend_from_slice(&(ch * 2).to_le_bytes());
    header.extend_from_slice(&16u16.to_le_bytes());
    header.extend_from_slice(b"data");
    header.extend_from_slice(&(data.len() as u32).to_le_bytes());
    f.write_all(&header).and_then(|_| f.write_all(&data)).expect("write wav");
}

fn main() {
    let dir = std::path::Path::new("target/demo");
    std::fs::create_dir_all(dir).expect("create target/demo");
    let names = ["flute", "recorder", "pan-flute", "shakuhachi", "clarinet", "saxophone"];
    // each instrument in a comfortable register
    let transpose = [12, 12, 0, 0, -5, -10];
    for (i, name) in names.iter().enumerate() {
        let mut synth = Aeraki::default();
        synth.params().instrument.set_normalized(i as f32 / 5.0);
        let out = render(&mut synth, transpose[i], true);
        let path = dir.join(format!("{}-{name}.wav", i + 1));
        write_wav(&path, &out);
        println!("{}", path.display());
    }
    for preset in aeraki::factory_presets() {
        let mut synth = Aeraki::default();
        let params = synth.params();
        let values = preset.values(&*params).expect("all ids known");
        for (param, v) in params.list().into_iter().zip(values) {
            param.set_normalized(v);
        }
        // the breath-controller preset is shown with a held breath
        if params.expression.value() != aeraki::dsp::Expression::Velocity {
            params.expression.set_normalized(0.0);
        }
        let out = render(&mut synth, 0, true);
        let slug = preset.name.to_lowercase().replace(' ', "-");
        let path = dir.join(format!("preset-{slug}.wav"));
        write_wav(&path, &out);
        println!("{}", path.display());
    }
}
