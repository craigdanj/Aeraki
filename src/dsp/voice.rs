//! One player on one instrument: breath, the bore model, and the sound
//! around it (breath noise, the tongued attack, body resonance).
//! Ichos's [`Voices`](ichos::voices::Voices) decides which voice plays which
//! note; a voice only makes the sound.

use super::instrument::{Model, Recipe};
use super::waveguide::{DcBlocker, Delay, MIN_DELAY, OnePole, Rng, jet, reed};
use super::{Control, Settings};
use ichos::dsp::{FilterMode, Svf, note_to_hz};
use ichos::voices::NoteState;
use std::f32::consts::TAU;

/// The lowest note any bore is sized for.
const LOWEST_HZ: f32 = 20.0;

/// How much the embouchure (0..1) scales the jet's length.
pub fn jet_stretch(embouchure: f32) -> f32 {
    1.12 - 0.20 * embouchure
}

#[derive(Debug)]
pub struct Voice {
    /// The key it's playing.
    pub note: u8,
    /// The pitch to play, in semitones (key, bend and glide), set every block.
    pub pitch: f32,
    /// How hard the player is blowing, 0..1: from velocity or a controller,
    /// set every block.
    pub dynamics: f32,
    velocity: f32,
    released: bool,
    sample_rate: f32,
    model: Model,

    /// The breath envelope, 0..1, and the smoothed dynamics.
    breath: f32,
    dynamics_smooth: f32,
    /// Seconds since the note was tongued, for the vibrato's delayed onset.
    age: f32,
    vibrato_phase: f32,
    /// The tongue's burst of air at the attack, decaying.
    chiff: f32,

    bore: Delay,
    /// The jet's delay (jet model) or the tube beyond the reed (conical).
    jet: Delay,
    /// Delay lengths in samples, as last set, so changes glide sample by sample.
    bore_len: f32,
    jet_len: f32,
    loop_filter: OnePole,
    loop_dc: DcBlocker,
    out_dc: DcBlocker,
    /// Radiation from the open end: the bore's pressure, differentiated a little.
    radiated: f32,
    body: [Svf; 2],
    air: Svf,
    chiff_band: Svf,

    /// Slow random wander of pitch and breath: (value, target, timer).
    wander: [(f32, f32, f32); 2],
    rng: Rng,
    /// A follower of the output level, for stealing and for knowing when the
    /// bore has fallen silent.
    level: f32,
    /// The current control block.
    block: Block,
}

impl Voice {
    pub fn new(sample_rate: f32, seed: u32) -> Self {
        let max = (sample_rate / LOWEST_HZ) as usize + 8;
        Self {
            note: 0,
            pitch: 60.0,
            dynamics: 1.0,
            velocity: 0.0,
            released: true,
            sample_rate,
            model: Model::Jet,
            breath: 0.0,
            dynamics_smooth: 0.0,
            age: 0.0,
            vibrato_phase: 0.0,
            chiff: 0.0,
            bore: Delay::new(max),
            jet: Delay::new(max),
            bore_len: 0.0,
            jet_len: 0.0,
            loop_filter: OnePole::default(),
            loop_dc: DcBlocker::new(18.0, sample_rate),
            out_dc: DcBlocker::new(25.0, sample_rate),
            radiated: 0.0,
            body: [Svf::new(FilterMode::BandPass), Svf::new(FilterMode::BandPass)],
            air: Svf::new(FilterMode::BandPass),
            chiff_band: Svf::new(FilterMode::BandPass),
            wander: [(0.0, 0.0, 0.0); 2],
            rng: Rng::new(seed),
            level: 0.0,
            block: Block::default(),
        }
    }

    /// Resizes the delay lines. Allocates: call from `prepare`, not `process`.
    pub fn set_sample_rate(&mut self, sample_rate: f32) {
        *self = Self {
            rng: self.rng,
            ..Self::new(sample_rate, 0)
        };
    }

    /// Clears the bore and every filter: the instrument is silent and still.
    fn clear(&mut self) {
        self.bore.clear();
        self.jet.clear();
        self.bore_len = 0.0;
        self.jet_len = 0.0;
        self.loop_filter.reset();
        self.loop_dc.reset();
        self.out_dc.reset();
        self.radiated = 0.0;
        for f in self.body.iter_mut().chain([&mut self.air, &mut self.chiff_band]) {
            f.reset();
        }
        self.level = 0.0;
        self.block.frames = 0;
    }

    fn begin(&mut self, note: &NoteState) {
        let silent = !self.is_sounding();
        self.note = note.key;
        self.pitch = note.pitch();
        self.velocity = note.velocity;
        self.released = false;
        self.age = 0.0;
        if silent {
            self.clear();
            self.breath = 0.0;
            self.vibrato_phase = self.rng.unit();
        } else {
            // a new tongued note on a sounding voice: the tongue briefly
            // stops the air, then lets it go again
            self.breath *= 0.4;
        }
        self.chiff = 0.35 + 0.65 * note.velocity;
    }

    /// Whether the key is still down (or held by a pedal).
    pub fn is_held(&self) -> bool {
        !self.released
    }

    /// How hard it's blowing now, 0..1.
    pub fn blowing(&self) -> f32 {
        self.breath * self.dynamics_smooth.clamp(0.0, 1.0)
    }

    /// The vibrato's position, in cycles.
    pub fn vibrato_phase(&self) -> f32 {
        self.vibrato_phase
    }

    fn is_sounding(&self) -> bool {
        !self.released || self.breath > 1e-4 || self.level > 1e-5
    }

    /// Moves wander `i` on by one block; returns it, -1..1.
    fn wander(&mut self, i: usize, seconds: f32, speed: f32) -> f32 {
        let (mut value, mut target, mut timer) = self.wander[i];
        timer -= seconds;
        if timer <= 0.0 {
            target = self.rng.bipolar();
            timer = (0.3 + 1.2 * self.rng.unit()) / speed;
        }
        value += (target - value) * (seconds * speed / 0.5).min(1.0);
        self.wander[i] = (value, target, timer);
        value
    }

    /// The bore (and jet) lengths, in samples, that sound `hz` with this
    /// recipe and loop filter: the period less every loop element's delay.
    fn lengths(&self, r: &Recipe, hz: f32, embouchure: f32) -> (f32, f32) {
        let sr = self.sample_rate;
        let hz = hz.clamp(LOWEST_HZ, 0.2 * sr);
        let w = TAU * hz / sr;
        let filter = OnePole::phase_delay(self.loop_filter.a, w);
        match r.model {
            Model::Jet => {
                // a tighter embouchure shortens the jet: brighter, and
                // closer to overblowing into the next register
                let stretch = jet_stretch(embouchure);
                let (pull, offset, tilt) = r.jet_tuning;
                let error = pull * (stretch - 1.0) + offset + tilt * (hz / 261.63).log2();
                let hz = hz * (-error / 1200.0).exp2();
                let w = TAU * hz / sr;
                let filter = OnePole::phase_delay(self.loop_filter.a, w);
                let dc = DcBlocker::phase_delay(self.loop_dc.r, w);
                let bore = sr / hz - filter - dc;
                (bore, (bore * r.jet_ratio * stretch).max(MIN_DELAY))
            }
            Model::Reed => (0.5 * sr / hz - filter, 0.0),
            Model::Conical => {
                let total = sr / hz - filter;
                (
                    (total * (1.0 - r.reed_position)).max(MIN_DELAY),
                    (total * r.reed_position).max(MIN_DELAY),
                )
            }
        }
    }

    /// Whether the voice needs [`control`](Self::control) before it runs:
    /// it has just started and has no bore length yet.
    pub fn needs_control(&self) -> bool {
        self.is_sounding() && self.block.frames == 0
    }

    /// Works out the next `frames` samples' pitch, breath and filters, from
    /// the settings and [`pitch`](Self::pitch) and
    /// [`dynamics`](Self::dynamics). The engine calls it on a fixed grid of
    /// control blocks, so the sound doesn't depend on the host's buffer size.
    pub fn control(&mut self, s: &Settings, c: &Control, frames: usize) {
        if !self.is_sounding() {
            return;
        }
        let r = s.instrument.recipe();
        if r.model != self.model {
            self.model = r.model;
            self.clear();
        }
        let sr = self.sample_rate;
        let seconds = frames as f32 / sr;

        // the recipe's poles are for 48 kHz; keep their corner at other rates
        let pole = r.damping.0 + (r.damping.1 - r.damping.0) * s.tone;
        self.loop_filter.a = pole.powf(48_000.0 / sr);

        // vibrato fades in after its delay, the way a player settles a note
        let onset = ((self.age - s.vibrato_delay) / 0.5).clamp(0.0, 1.0);
        let onset = onset * onset * (3.0 - 2.0 * onset);
        let depth = (s.vibrato_depth + c.wheel_vibrato).min(1.0) * onset;
        // where the vibrato will be by the end of this block
        let vib_step = s.vibrato_rate / sr;
        let vib_end = ((self.vibrato_phase + vib_step * frames as f32) * TAU).sin();

        let pitch_wander = self.wander(0, seconds, 1.0) * s.humanise * 7.0;
        let breath_wander = self.wander(1, seconds, 1.6) * s.humanise * 0.06;
        let cents = depth * r.vibrato_cents * vib_end + pitch_wander;
        let hz = note_to_hz(self.pitch + cents / 100.0);
        let (bore_target, jet_target) = self.lengths(&r, hz, s.embouchure);
        if self.bore_len <= 0.0 {
            self.bore_len = bore_target;
            self.jet_len = jet_target;
        }

        // reed models: lip pressure moves the reed's rest opening and stiffness
        let lip = s.embouchure - 0.5;
        let tau = |seconds: f32| 1.0 - (-1.0 / (seconds.max(0.001) * sr)).exp();
        let rate = sr as f64;
        for (k, (hz, q, _)) in r.body.iter().enumerate() {
            self.body[k].set(hz.min(0.45 * sr), *q, rate);
        }
        self.air.set(r.air.0.min(0.45 * sr), r.air.1, rate);
        self.chiff_band.set(r.chiff.min(0.45 * sr), 1.4, rate);

        self.block = Block {
            frames,
            bore_step: (bore_target - self.bore_len) / frames as f32,
            jet_step: (jet_target - self.jet_len) / frames as f32,
            depth,
            vib_step,
            reed_offset: r.reed_offset - 0.12 * lip,
            reed_slope: r.reed_slope * (1.0 + 0.5 * lip),
            max_pressure: (r.pressure.0 + (r.pressure.1 - r.pressure.0) * s.breath)
                * (1.0 + breath_wander),
            noise: r.noise * s.noise * 2.0,
            attack: tau(s.attack / 3.0),
            release: tau(s.release / 3.0),
            follow: tau(0.012),
            chiff_decay: tau(0.035),
            level_decay: tau(0.05),
            body_gain: [r.body[0].2, r.body[1].2].map(|g| g * s.body * 2.0),
            recipe: r,
        };
    }

    /// Adds this voice into `out` (mono), at most the rest of its control
    /// block.
    pub fn run(&mut self, s: &Settings, out: &mut [f32]) {
        if !self.is_sounding() || self.block.frames == 0 {
            return;
        }
        let b = self.block;
        let r = &b.recipe;
        let n_out = out.len().min(b.frames);
        self.block.frames -= n_out;
        self.age += n_out as f32 / self.sample_rate;

        for o in out[..n_out].iter_mut() {
            self.bore_len += b.bore_step;
            self.jet_len += b.jet_step;
            let target = if self.released { 0.0 } else { 1.0 };
            let coef = if target > self.breath { b.attack } else { b.release };
            self.breath += (target - self.breath) * coef;
            self.dynamics_smooth += (self.dynamics - self.dynamics_smooth) * b.follow;
            self.chiff -= self.chiff * b.chiff_decay;

            self.vibrato_phase = (self.vibrato_phase + b.vib_step).fract();
            let vib = (self.vibrato_phase * TAU).sin() * b.depth;
            let d = self.dynamics_smooth.clamp(0.0, 1.0);
            // the reed or jet needs a little pressure before it speaks, so
            // dynamics play above that threshold, fading in at the very bottom
            let blow = self.breath * (0.62 + 0.38 * d) * (d / 0.12).min(1.0);
            let n = self.rng.bipolar();
            let tongue = self.chiff * s.chiff;
            let p = b.max_pressure * blow * (1.0 + r.vibrato_breath * vib);

            let y = match r.model {
                Model::Jet => {
                    let p = p + b.noise * n * blow + 0.4 * tongue * n;
                    let bore_out = self.bore.read(self.bore_len);
                    let back = self.loop_dc.process(self.loop_filter.process(bore_out)) * r.loss;
                    let into_jet = p - r.jet_reflection * back;
                    let across = self.jet.read(self.jet_len);
                    self.jet.write(into_jet);
                    let y = jet(across) + r.end_reflection * back;
                    self.bore.write(y);
                    y
                }
                Model::Reed => {
                    let p = p + p * b.noise * n + 0.2 * tongue * n;
                    let bore_out = self.bore.read(self.bore_len);
                    let back = -r.loss * self.loop_filter.process(bore_out);
                    let diff = back - p;
                    let y = p + diff * reed(diff, b.reed_offset, b.reed_slope);
                    self.bore.write(y);
                    y
                }
                Model::Conical => {
                    let p = p + p * b.noise * n + 0.2 * tongue * n;
                    let bell = self.bore.read(self.bore_len);
                    let back = -r.loss * self.loop_filter.process(bell);
                    let y = back - self.jet.read(self.jet_len);
                    let diff = p - y;
                    self.jet.write(back);
                    self.bore
                        .write(p - diff * reed(diff, b.reed_offset, b.reed_slope) - back);
                    y
                }
            };

            // what leaves the instrument: the bore's pressure, radiated
            let y = self.out_dc.process(y);
            let radiated = y - 0.55 * self.radiated;
            self.radiated = y;
            let body = b.body_gain[0] * self.body[0].process(radiated)
                + b.body_gain[1] * self.body[1].process(radiated);
            let n2 = self.rng.bipolar();
            let air = self.air.process(n2) * self.breath * d * s.air * 0.35;
            let chiff = self.chiff_band.process(n2) * tongue * 0.25;
            let x = (radiated + body) * (0.3 + 0.7 * d) + air + chiff;
            let x = if x.is_finite() { x * r.level } else { 0.0 };
            *o += x;
            self.level += (x.abs() - self.level) * b.level_decay;
        }
        // a bore that went unstable is cleared rather than left screaming
        if !self.level.is_finite() || self.level > 8.0 {
            self.clear();
        }
    }
}

/// What [`Voice::control`] works out for one control block.
#[derive(Debug, Clone, Copy)]
struct Block {
    /// Samples left in the block.
    frames: usize,
    bore_step: f32,
    jet_step: f32,
    depth: f32,
    vib_step: f32,
    reed_offset: f32,
    reed_slope: f32,
    max_pressure: f32,
    noise: f32,
    attack: f32,
    release: f32,
    follow: f32,
    chiff_decay: f32,
    level_decay: f32,
    body_gain: [f32; 2],
    recipe: Recipe,
}

impl Default for Block {
    fn default() -> Self {
        Self {
            frames: 0,
            bore_step: 0.0,
            jet_step: 0.0,
            depth: 0.0,
            vib_step: 0.0,
            reed_offset: 0.0,
            reed_slope: 0.0,
            max_pressure: 0.0,
            noise: 0.0,
            attack: 0.0,
            release: 0.0,
            follow: 0.0,
            chiff_decay: 0.0,
            level_decay: 0.0,
            body_gain: [0.0; 2],
            recipe: super::instrument::Instrument::Flute.recipe(),
        }
    }
}

impl ichos::voices::Voice for Voice {
    fn start(&mut self, note: &NoteState) {
        self.begin(note);
    }

    fn release(&mut self, _note: &NoteState) {
        self.released = true;
    }

    fn is_active(&self) -> bool {
        self.is_sounding()
    }

    fn reset(&mut self) {
        self.released = true;
        self.breath = 0.0;
        self.chiff = 0.0;
        self.clear();
    }

    fn level(&self) -> f32 {
        self.level
    }
}
