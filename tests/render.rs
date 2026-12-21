//! Renders the whole instrument offline, as a host would run it, and checks
//! that it plays in tune, sounds like its family, and behaves like a player.

use aeraki::Aeraki;
use ichos::params::Param;
use ichos::prelude::*;

const SR: f64 = 48_000.0;

fn on(time: u32, key: u8, velocity: f32) -> Event {
    Event::new(
        time,
        EventKind::NoteOn {
            channel: 0,
            key,
            velocity,
            note_id: -1,
        },
    )
}
fn off(time: u32, key: u8) -> Event {
    Event::new(
        time,
        EventKind::NoteOff {
            channel: 0,
            key,
            velocity: 0.0,
            note_id: -1,
        },
    )
}
fn sec(s: f64) -> u32 {
    (s * SR) as u32
}

fn peak(x: &[f32]) -> f32 {
    x.iter().fold(0.0f32, |m, s| m.max(s.abs()))
}

fn rms(x: &[f32]) -> f32 {
    (x.iter().map(|s| s * s).sum::<f32>() / x.len().max(1) as f32).sqrt()
}

/// A dry, steady instrument: no reverb, vibrato or drift, so pitch and
/// spectrum can be measured.
fn steady(instrument: usize) -> Aeraki {
    let synth = Aeraki::default();
    let p = synth.params();
    p.instrument.set_normalized(instrument as f32 / 5.0);
    p.reverb.set_normalized(0.0);
    p.vibrato_depth.set_normalized(0.0);
    p.humanise.set_normalized(0.0);
    synth
}

/// The fundamental, by McLeod's normalised square difference: the first
/// peak of the NSDF that comes close to the highest, refined between lags.
/// Normalising keeps a strong 2nd harmonic from being taken for the pitch,
/// and taking the first strong peak keeps two periods from being taken for one.
fn pitch(x: &[f32], sr: f32) -> f32 {
    let (lo, hi) = ((sr / 2500.0) as usize, (sr / 50.0) as usize);
    let n = x.len() - hi;
    let nsdf: Vec<f32> = (0..=hi)
        .map(|lag| {
            let (mut r, mut m) = (0.0f64, 0.0f64);
            for i in 0..n {
                let (a, b) = (x[i] as f64, x[i + lag] as f64);
                r += a * b;
                m += a * a + b * b;
            }
            (2.0 * r / m.max(1e-12)) as f32
        })
        .collect();
    let is_peak = |i: usize| i > lo && i < hi && nsdf[i] > nsdf[i - 1] && nsdf[i] >= nsdf[i + 1];
    let top = (lo..hi).filter(|i| is_peak(*i)).map(|i| nsdf[i]).fold(0.0, f32::max);
    let i = (lo..hi)
        .find(|i| is_peak(*i) && nsdf[*i] > 0.9 * top)
        .expect("a periodic signal");
    let (a, b, c) = (nsdf[i - 1], nsdf[i], nsdf[i + 1]);
    let shift = 0.5 * (a - c) / (a - 2.0 * b + c);
    sr / (i as f32 + shift)
}

/// The level of harmonic `k` of `f0`, by correlating with a sine and cosine.
fn harmonic(x: &[f32], f0: f32, k: usize, sr: f32) -> f32 {
    let w = std::f32::consts::TAU * f0 * k as f32 / sr;
    let (mut s, mut c) = (0.0f64, 0.0f64);
    for (n, v) in x.iter().enumerate() {
        s += (*v * (w * n as f32).sin()) as f64;
        c += (*v * (w * n as f32).cos()) as f64;
    }
    ((s * s + c * c).sqrt() / x.len() as f64) as f32
}

/// Holds `key` for a second and returns the steady second half.
fn hold(synth: &mut Aeraki, key: u8, sample_rate: f64) -> Vec<f32> {
    let out = ichos::render(synth, sample_rate, 256, sample_rate as usize, &[on(0, key, 0.8)]);
    out[0][sample_rate as usize / 2..].to_vec()
}

fn cents(f: f32, key: u8) -> f32 {
    1200.0 * (f / (440.0 * 2f32.powf((key as f32 - 69.0) / 12.0))).log2()
}

#[test]
fn every_instrument_plays_in_tune_across_its_range() {
    for instrument in 0..6 {
        for key in [55u8, 60, 67, 72, 79] {
            let mut synth = steady(instrument);
            let x = hold(&mut synth, key, SR);
            assert!(rms(&x) > 0.02, "instrument {instrument} key {key} is silent");
            let c = cents(pitch(&x, SR as f32), key);
            assert!(c.abs() < 15.0, "instrument {instrument} key {key}: {c:+.1} cents");
        }
    }
}

#[test]
fn it_stays_in_tune_at_other_sample_rates() {
    for sr in [44_100.0, 96_000.0] {
        for instrument in [0usize, 3, 4, 5] {
            let mut synth = steady(instrument);
            let x = hold(&mut synth, 64, sr);
            let c = cents(pitch(&x, sr as f32), 64);
            assert!(c.abs() < 15.0, "instrument {instrument} at {sr}: {c:+.1} cents");
        }
    }
}

#[test]
fn the_clarinet_favours_odd_harmonics_and_the_flute_and_sax_do_not() {
    let ratio = |instrument: usize| {
        let mut synth = steady(instrument);
        let x = hold(&mut synth, 55, SR);
        let f0 = pitch(&x, SR as f32);
        let h = |k| harmonic(&x, f0, k, SR as f32);
        (h(2) + h(4)) / (h(3) + h(5))
    };
    let clarinet = ratio(4);
    let flute = ratio(0);
    let sax = ratio(5);
    println!("even/odd: clarinet {clarinet:.2} flute {flute:.2} sax {sax:.2}");
    assert!(clarinet < 0.5, "clarinet even/odd {clarinet}");
    assert!(sax > 2.0 * clarinet, "sax even/odd {sax}");
    assert!(flute > 2.0 * clarinet, "flute even/odd {flute}");
}

#[test]
fn every_instrument_plays_a_phrase_below_clipping() {
    for instrument in 0..6 {
        let mut synth = Aeraki::default();
        synth
            .params()
            .instrument
            .set_normalized(instrument as f32 / 5.0);
        let mut events = Vec::new();
        for (i, key) in [60u8, 62, 64, 65, 67, 72].iter().enumerate() {
            let t = 0.4 * i as f64;
            events.push(on(sec(t), *key, 0.6 + 0.07 * i as f32));
            events.push(off(sec(t + 0.42), *key)); // overlapping: slurred
        }
        let out = ichos::render(&mut synth, SR, 256, 4 * SR as usize, &events);
        let (l, r) = (&out[0], &out[1]);
        assert!(l.iter().chain(r).all(|s| s.is_finite()), "instrument {instrument}");
        let p = peak(l).max(peak(r));
        println!("instrument {instrument}: peak {p:.3}");
        assert!(p > 0.05 && p < 1.0, "instrument {instrument}: peak {p}");
    }
}

#[test]
fn legato_slurs_without_a_gap_and_mono_re_tongues() {
    // two overlapping notes; look at the level around the change
    let dip = |mode: f32| {
        let synth = steady(0);
        synth.params().mode.set_normalized(mode);
        synth.params().chiff.set_normalized(0.0);
        synth.params().air.set_normalized(0.0);
        let mut synth = synth;
        let out = ichos::render(
            &mut synth,
            SR,
            256,
            2 * SR as usize,
            &[on(0, 67, 0.8), on(sec(1.0), 69, 0.8), off(sec(1.05), 67)],
        );
        let before = rms(&out[0][sec(0.8) as usize..sec(0.95) as usize]);
        let during = (0..20)
            .map(|k| {
                let s = sec(1.0) as usize + k * 480;
                rms(&out[0][s..s + 480])
            })
            .fold(f32::MAX, f32::min);
        during / before
    };
    let legato = dip(0.5);
    let mono = dip(0.0);
    println!("legato keeps {legato:.2}, mono keeps {mono:.2}");
    assert!(legato > 0.5, "legato dips to {legato}");
    assert!(mono < legato, "mono re-tongues ({mono} vs {legato})");
}

#[test]
fn a_breath_controller_is_the_only_source_of_air() {
    let render = |breath: f32| {
        let synth = steady(4);
        synth.params().expression.set_normalized(2.0 / 3.0);
        synth.params().air.set_normalized(0.0);
        let mut synth = synth;
        let cc = Event::new(
            0,
            EventKind::ControlChange {
                channel: 0,
                cc: 2,
                value: breath,
            },
        );
        let out = ichos::render(&mut synth, SR, 256, SR as usize, &[cc, on(0, 60, 1.0)]);
        rms(&out[0][SR as usize / 2..])
    };
    let silent = render(0.0);
    let soft = render(0.5);
    let loud = render(1.0);
    println!("breath 0: {silent:.4}  0.5: {soft:.4}  1: {loud:.4}");
    assert!(silent < 1e-3, "{silent}");
    assert!(soft > 0.01 && loud > soft, "{soft} {loud}");
}

#[test]
fn a_note_rings_out_through_the_room_then_stops() {
    let mut synth = Aeraki::default();
    let params = synth.params();
    params.reverb.set_plain(0.4);
    params.room.set_plain(1.5);
    let out = ichos::render(
        &mut synth,
        SR,
        128,
        5 * SR as usize,
        &[on(0, 72, 0.8), off(SR as u32, 72)],
    );
    let held = rms(&out[0][SR as usize / 4..SR as usize]);
    assert!(held > 0.01 && held < 0.5, "rms {held}");
    let ringing = rms(&out[0][(1.3 * SR) as usize..(1.5 * SR) as usize]);
    assert!(ringing > 1e-4, "ringing {ringing}");
    let tail = peak(&out[0][4 * SR as usize..]);
    assert!(tail < 1e-3, "tail {tail}");
}

#[test]
fn block_size_does_not_change_the_sound() {
    let render = |block| {
        let mut synth = Aeraki::default();
        ichos::render(
            &mut synth,
            SR,
            block,
            SR as usize / 2,
            &[on(100, 60, 0.8), on(3_333, 67, 0.7), off(10_000, 60)],
        )
    };
    let a = render(64);
    let b = render(500);
    let diff = a[0]
        .iter()
        .zip(&b[0])
        .fold(0.0f32, |m, (x, y)| m.max((x - y).abs()));
    // the model's feedback loop amplifies the tiniest difference, and
    // glides step per host buffer: allow -50 dB
    assert!(diff < 3e-3, "{diff}");
}

#[test]
fn every_factory_preset_loads_and_plays() {
    let presets = aeraki::factory_presets();
    assert!(presets.len() >= 14);
    for preset in presets {
        let mut synth = Aeraki::default();
        let params = synth.params();
        let values = preset.values(&*params).expect("all ids known");
        for (param, v) in ichos::params::Params::list(&*params)
            .into_iter()
            .zip(values)
        {
            param.set_normalized(v);
        }
        let mut events = vec![
            on(0, 60, 0.8),
            on(sec(0.6), 64, 0.8),
            off(sec(0.65), 60),
            off(sec(1.5), 64),
        ];
        // the breath-controller preset needs breath
        events.insert(
            0,
            Event::new(
                0,
                EventKind::ControlChange {
                    channel: 0,
                    cc: 2,
                    value: 0.8,
                },
            ),
        );
        let out = ichos::render(&mut synth, SR, 256, 2 * SR as usize, &events);
        let p = peak(&out[0]).max(peak(&out[1]));
        println!("{}: peak {p:.3}", preset.name);
        assert!(p > 0.02 && p < 1.0, "{}: peak {p}", preset.name);
    }
}
