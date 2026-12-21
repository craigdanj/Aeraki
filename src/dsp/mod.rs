//! The instrument engine: a pool of voices, the player's expression and the
//! room. Ichos's [`Voices`] does the note handling: mono, legato and poly
//! play, glide, pitch bend, pedals and reporting note ends to the host.
//! Everything here runs on the audio thread and never allocates after
//! [`Engine::new`] or [`Engine::set_sample_rate`].

pub mod instrument;
pub mod voice;
pub mod waveguide;

use ichos::dsp::Reverb;
use ichos::voices::{Glide, Stealing, VoiceConfig, VoiceMode, Voices};
use ichos::{EventKind, EventOutput};
use instrument::Instrument;
use voice::Voice;

/// Voices in poly mode: a small ensemble.
pub const POLYPHONY: usize = 8;

/// How notes are played.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum PlayMode {
    /// One note at a time, each one tongued.
    Mono,
    /// One note at a time; overlapping notes slur without a new attack.
    #[default]
    Legato,
    /// Chords, as a section of players.
    Poly,
}

impl PlayMode {
    pub const ALL: [PlayMode; 3] = [PlayMode::Mono, PlayMode::Legato, PlayMode::Poly];
}

/// What tells the instrument how hard the player is blowing.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Expression {
    /// Each note's velocity, held for the note.
    #[default]
    Velocity,
    /// The mod wheel, live.
    ModWheel,
    /// A breath controller (MIDI CC 2), live.
    Breath,
    /// Channel or polyphonic aftertouch, live.
    Aftertouch,
}

impl Expression {
    pub const ALL: [Expression; 4] = [
        Expression::Velocity,
        Expression::ModWheel,
        Expression::Breath,
        Expression::Aftertouch,
    ];
}

/// Parameters, as plain values, applied once per block.
#[derive(Debug, Clone)]
pub struct Settings {
    pub instrument: Instrument,
    /// Blowing pressure, 0..1.
    pub breath: f32,
    /// Jet length or lip pressure on the reed, 0..1.
    pub embouchure: f32,
    /// Dark to bright, 0..1: the bore's losses.
    pub tone: f32,
    /// Body resonance, 0..1.
    pub body: f32,
    /// Breath noise in the model, the air heard around the tone, and the
    /// tongued attack, 0..1 each.
    pub noise: f32,
    pub air: f32,
    pub chiff: f32,
    /// Slow wander of pitch and breath, 0..1.
    pub humanise: f32,
    /// Breath attack and release, seconds.
    pub attack: f32,
    pub release: f32,
    /// Vibrato rate (Hz), depth (0..1) and how long after the attack it
    /// fades in (seconds).
    pub vibrato_rate: f32,
    pub vibrato_depth: f32,
    pub vibrato_delay: f32,
    pub mode: PlayMode,
    pub expression: Expression,
    /// Slide time between slurred notes, seconds.
    pub glide: f32,
    /// Octaves to transpose by.
    pub octave: i32,
    /// Reverb mix (0..1) and the room's decay (seconds).
    pub reverb: f32,
    pub room: f32,
    /// Output gain (linear).
    pub volume: f32,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            instrument: Instrument::Flute,
            breath: 0.6,
            embouchure: 0.5,
            tone: 0.5,
            body: 0.5,
            noise: 0.5,
            air: 0.35,
            chiff: 0.5,
            humanise: 0.35,
            attack: 0.06,
            release: 0.12,
            vibrato_rate: 5.2,
            vibrato_depth: 0.35,
            vibrato_delay: 0.35,
            mode: PlayMode::Legato,
            expression: Expression::Velocity,
            glide: 0.045,
            octave: 0,
            reverb: 0.3,
            room: 2.2,
            volume: 0.5,
        }
    }
}

/// What every voice shares within one control block.
#[derive(Debug, Clone, Copy)]
pub struct Control {
    pub sample_rate: f32,
    /// Extra vibrato depth from the mod wheel, 0..1.
    pub wheel_vibrato: f32,
}

/// Samples per control block: pitch, vibrato and drift are updated this often.
const BLOCK: usize = 32;

#[derive(Debug)]
pub struct Engine {
    sample_rate: f32,
    voices: Voices<Voice>,
    settings: Settings,
    /// Notes sounding and not released.
    held: [bool; 128],
    /// Mod wheel and breath controller, 0..1.
    wheel: f32,
    breath_cc: f32,
    reverb: Reverb,
    /// Samples of reverb tail still to play once every voice is silent.
    tail: usize,
    /// The newest sounding voice's breath and vibrato, for the panel.
    breath_shown: f32,
    vibrato_shown: f32,
    scratch: [f32; BLOCK],
    /// Samples into the current control block.
    grid: usize,
}

fn voice_config(s: &Settings) -> VoiceConfig {
    let (polyphony, mode, glide) = match s.mode {
        PlayMode::Mono => (1, VoiceMode::Mono, Glide::Legato),
        PlayMode::Legato => (1, VoiceMode::Legato, Glide::Legato),
        PlayMode::Poly => (POLYPHONY, VoiceMode::Poly, Glide::Off),
    };
    VoiceConfig {
        polyphony,
        mode,
        stealing: Stealing::Oldest,
        glide,
        glide_time: s.glide.max(0.0),
        control_frames: BLOCK,
        ..VoiceConfig::default()
    }
}

impl Engine {
    pub fn new(sample_rate: f32) -> Self {
        let settings = Settings::default();
        let voices = Voices::new(voice_config(&settings), sample_rate as f64, |i| {
            Voice::new(sample_rate, 1 + i as u32)
        });
        let mut engine = Self {
            sample_rate,
            voices,
            settings,
            held: [false; 128],
            wheel: 0.0,
            breath_cc: 0.0,
            reverb: Reverb::default(),
            tail: 0,
            breath_shown: 0.0,
            vibrato_shown: 0.0,
            scratch: [0.0; BLOCK],
            grid: 0,
        };
        engine.set_sample_rate(sample_rate);
        engine
    }

    /// Resizes the bores. Allocates: call from `prepare`.
    pub fn set_sample_rate(&mut self, sample_rate: f32) {
        self.sample_rate = sample_rate;
        self.voices.set_sample_rate(sample_rate as f64);
        self.voices
            .voices_mut()
            .for_each(|v| v.set_sample_rate(sample_rate));
        self.reverb.prepare(sample_rate as f64, 2);
    }

    pub fn apply(&mut self, settings: &Settings) {
        let config = voice_config(settings);
        if config != *self.voices.config() {
            self.voices.set_config(config);
        }
        self.settings.clone_from(settings);
        let s = &self.settings;
        // values come from parameters whose ranges sit inside these
        let _ = self.reverb.set(
            s.room.clamp(0.1, 15.0),
            s.reverb.clamp(0.0, 1.0),
            6_500.0,
            14.0,
            0.8,
            0.35,
        );
    }

    /// Silences everything at once.
    pub fn reset(&mut self) {
        self.voices.reset();
        self.held = [false; 128];
        self.reverb.reset();
        self.tail = 0;
        self.grid = 0;
    }

    /// Handles a note, controller, bend or expression event.
    pub fn handle(&mut self, event: &EventKind) {
        match *event {
            EventKind::ControlChange { cc: CC_MOD_WHEEL, value, .. } => {
                self.wheel = value.clamp(0.0, 1.0);
            }
            EventKind::ControlChange { cc: CC_BREATH, value, .. } => {
                self.breath_cc = value.clamp(0.0, 1.0);
            }
            EventKind::ControlChange { cc: CC_ALL_SOUND_OFF, .. } => self.reset(),
            _ => {
                self.voices.handle(event);
            }
        }
        self.refresh_held();
    }

    /// Plays a key on MIDI channel 1.
    pub fn note_on(&mut self, key: u8, velocity: f32) {
        self.handle(&EventKind::NoteOn {
            channel: 0,
            key,
            velocity,
            note_id: -1,
        });
    }

    /// Releases a key on MIDI channel 1.
    pub fn note_off(&mut self, key: u8) {
        self.handle(&EventKind::NoteOff {
            channel: 0,
            key,
            velocity: 0.0,
            note_id: -1,
        });
    }

    /// Notes that ended since the last call, for the host.
    pub fn take_note_ends(&mut self, out: &mut EventOutput, time: u32) {
        self.voices.take_note_ends(out, time);
    }

    fn refresh_held(&mut self) {
        self.held = [false; 128];
        for v in self.voices.voices_mut() {
            if v.is_held() {
                self.held[v.note as usize & 127] = true;
            }
        }
    }

    /// Whether a note is sounding and not released.
    pub fn is_key_down(&self, note: u8) -> bool {
        self.held[note as usize & 127]
    }

    /// Whether anything is still sounding, the reverb tail included.
    pub fn is_active(&self) -> bool {
        self.tail > 0 || self.voices.is_active()
    }

    /// How hard the newest voice is blowing (0..1) and its vibrato's phase
    /// (cycles) and depth, for the panel.
    pub fn breath(&self) -> f32 {
        self.breath_shown
    }

    pub fn vibrato(&self) -> f32 {
        self.vibrato_shown
    }

    /// Renders, splitting at the fixed control grid: every [`BLOCK`]
    /// samples, counted from the start, the voices work out their pitch and
    /// breath. A voice that starts between grid lines works them out at once
    /// for the rest of its block.
    pub fn render(&mut self, left: &mut [f32], right: &mut [f32]) {
        let mut start = 0;
        while start < left.len() {
            let len = (BLOCK - self.grid).min(left.len() - start);
            let end = start + len;
            self.render_block(&mut left[start..end], &mut right[start..end]);
            self.grid = (self.grid + len) % BLOCK;
            start = end;
        }
    }

    fn render_block(&mut self, left: &mut [f32], right: &mut [f32]) {
        let frames = left.len();
        let s = &self.settings;
        let control = Control {
            sample_rate: self.sample_rate,
            wheel_vibrato: if s.expression == Expression::ModWheel {
                0.0
            } else {
                0.6 * self.wheel
            },
        };
        let on_grid = self.grid == 0;
        let left_in_block = BLOCK - self.grid;
        let dry = &mut self.scratch[..frames];
        dry.fill(0.0);
        let transpose = 12.0 * s.octave as f32;
        let mut shown = None;
        for (v, note) in self.voices.active_mut() {
            if on_grid || v.needs_control() {
                v.pitch = note.pitch() + transpose;
                v.dynamics = match s.expression {
                    Expression::Velocity => 0.55 + 0.45 * note.velocity,
                    Expression::ModWheel => self.wheel,
                    Expression::Breath => self.breath_cc,
                    Expression::Aftertouch => note.pressure(),
                };
                v.control(&self.settings, &control, left_in_block);
            }
            v.run(&self.settings, dry);
            shown = Some((v.blowing(), v.vibrato_phase()));
        }
        // moves glides on and frees voices that have gone quiet
        self.voices.advance(frames as u32);
        if let Some((breath, vibrato)) = shown {
            self.breath_shown = breath;
            self.vibrato_shown = vibrato;
        } else {
            self.breath_shown *= 0.98;
        }

        if self.voices.is_active() {
            self.tail = ((self.settings.room + 0.5) * self.sample_rate) as usize;
        } else {
            self.tail = self.tail.saturating_sub(frames);
        }
        let gain = self.settings.volume;
        for i in 0..frames {
            let mut frame = [dry[i], dry[i]];
            self.reverb.process_frame(&mut frame);
            left[i] = ceiling(frame[0] * gain);
            right[i] = ceiling(frame[1] * gain);
        }
        self.refresh_held();
    }
}

/// Leaves the signal alone up to 0.8, then rounds it off so it never passes 1.
#[inline]
fn ceiling(x: f32) -> f32 {
    let a = x.abs();
    if a <= 0.8 {
        x
    } else {
        x.signum() * (0.8 + 0.2 * ((a - 0.8) / 0.2).tanh())
    }
}

/// The mod wheel: breath when it's the expression source, else vibrato.
pub const CC_MOD_WHEEL: u8 = 1;
/// A breath controller.
pub const CC_BREATH: u8 = 2;
pub const CC_ALL_SOUND_OFF: u8 = 120;
