//! The crug (egui) front panel: the fallback when the Vello panel can't
//! run (no usable GPU, or `ICHOS_GUI=egui`). Built with crug's vintage skin: walnut,
//! bakelite and amber lamps, which suit a woodwind.



use crate::dsp::{Expression, instrument::Instrument};
use crate::params::WindParams;
use crate::status::Status;
use super::controls::{int_knob, knob, segmented};
use crug::prelude::*;
use ichos::gui::egui::{self, Align2, Color32, FontId, Key, Pos2, Ui, Vec2};
use ichos::gui::{EguiEditor, PresetBar, undo_buttons};
use ichos::prelude::*;
use ichos::{EventSender, PresetLibrary};
use std::sync::Mutex;

/// Window size.
pub const SIZE: (u32, u32) = (1120, 870);

/// Accents from the vintage palette: amber for the instrument and its
/// output, brass for the breath, sage for the vibrato, brick for playing.
const AMBER: Color32 = Color32::from_rgb(0xFF, 0x96, 0x00);
const BRASS: Color32 = Color32::from_rgb(0xC6, 0x9F, 0x60);
const SAGE: Color32 = Color32::from_rgb(120, 168, 146);
const BRICK: Color32 = Color32::from_rgb(214, 86, 58);

/// Lowest and highest key on the panel's keyboard.
const LOW_KEY: u8 = 36;
const HIGH_KEY: u8 = 96;

/// The computer keys that play notes, a semitone apart from C.
const PLAY_KEYS: [Key; 17] = [
    Key::A,
    Key::W,
    Key::S,
    Key::E,
    Key::D,
    Key::F,
    Key::T,
    Key::G,
    Key::Y,
    Key::H,
    Key::U,
    Key::J,
    Key::K,
    Key::O,
    Key::L,
    Key::P,
    Key::Semicolon,
];

/// Everything the panel keeps between frames.
pub struct Panel {
    params: Arc<WindParams>,
    status: Arc<Status>,
    tx: Arc<Mutex<EventSender>>,
    presets: PresetBar,
    /// Notes sounding from anywhere (MIDI, mouse, computer keys).
    held: Vec<u8>,
    scope: Vec<f32>,
    /// Computer keys down, with the note each started.
    typing: Vec<(Key, u8)>,
    octave: i32,
    wheel: f32,
    meter: (f32, f32),
}

impl Panel {
    pub fn new(
        params: Arc<WindParams>,
        status: Arc<Status>,
        tx: Arc<Mutex<EventSender>>,
        library: PresetLibrary,
    ) -> Self {
        Self {
            params,
            status,
            tx,
            presets: PresetBar::new(library),
            held: Vec::with_capacity(128),
            scope: Vec::with_capacity(crate::status::SCOPE_LEN),
            typing: Vec::new(),
            octave: 0,
            wheel: 0.0,
            meter: (0.0, 0.0),
        }
    }

    fn send(&self, kind: EventKind) {
        if let Ok(mut tx) = self.tx.lock() {
            tx.send(kind);
        }
    }

    fn note(&self, key: u8, velocity: Option<f32>) {
        self.send(match velocity {
            Some(velocity) => EventKind::NoteOn {
                channel: 0,
                key,
                velocity,
                note_id: -1,
            },
            None => EventKind::NoteOff {
                channel: 0,
                key,
                velocity: 0.0,
                note_id: -1,
            },
        });
    }

    /// Plays notes from the computer keyboard (A W S E D … ;), Z and X
    /// changing octave. Not while a text field has the keyboard.
    fn computer_keys(&mut self, ui: &Ui) {
        if ui.ctx().egui_wants_keyboard_input() {
            return;
        }
        let events = ui.input(|i| i.events.clone());
        for e in events {
            let egui::Event::Key {
                key,
                pressed,
                repeat,
                modifiers,
                ..
            } = e
            else {
                continue;
            };
            if repeat || modifiers.command || modifiers.ctrl || modifiers.alt {
                continue;
            }
            if pressed {
                match key {
                    Key::Z => self.octave = (self.octave - 1).max(-3),
                    Key::X => self.octave = (self.octave + 1).min(3),
                    _ => {
                        if let Some(i) = PLAY_KEYS.iter().position(|k| *k == key) {
                            let note = (60 + 12 * self.octave + i as i32).clamp(0, 127) as u8;
                            if !self.typing.iter().any(|(k, _)| *k == key) {
                                self.typing.push((key, note));
                                self.note(note, Some(0.75));
                            }
                        }
                    }
                }
            } else if let Some(i) = self.typing.iter().position(|(k, _)| *k == key) {
                let (_, note) = self.typing.swap_remove(i);
                self.note(note, None);
            }
        }
    }

    pub fn show(&mut self, ui: &mut Ui) {
        let theme = Theme::vintage();
        theme.apply_to_egui(ui.ctx());
        crug::set_theme(ui.ctx(), theme.clone());
        self.computer_keys(ui);
        self.status.held(&mut self.held);
        self.status.scope(&mut self.scope);
        let peaks = self.status.take_peaks();
        let fall = 0.9;
        self.meter = (
            peaks.0.max(self.meter.0 * fall),
            peaks.1.max(self.meter.1 * fall),
        );
        // the scope, meters and vibrato move continuously
        ui.ctx().request_repaint();

        let rect = ui.max_rect();
        ui.painter()
            .rect_filled(rect, 0.0, theme.palette.background);
        ui.spacing_mut().item_spacing = Vec2::new(12.0, 12.0);

        Chassis::new().margin(16).radius(14.0).show(ui, |ui| {
            ui.set_width(ui.available_width() - 4.0);
            self.header(ui);
            ui.horizontal_top(|ui| {
                self.instrument(ui);
                self.output(ui);
            });
            ui.horizontal_top(|ui| {
                self.breath(ui);
                self.vibrato(ui);
                self.space(ui);
            });
            self.playing(ui);
            self.keys(ui);
        });
    }

    fn dim(ui: &Ui, text: &str) -> egui::RichText {
        egui::RichText::new(text)
            .size(10.5)
            .color(crug::theme(ui.ctx()).palette.text_dim)
    }

    fn header(&mut self, ui: &mut Ui) {
        ui.horizontal(|ui| {
            let (r, _) = ui.allocate_exact_size(Vec2::new(150.0, 30.0), egui::Sense::hover());
            let p = ui.painter();
            let font = FontId::proportional(25.0);
            // a lamp-lit glow under the lettering
            for (offset, alpha) in [(2.5, 26), (1.2, 52)] {
                for d in [
                    Vec2::new(offset, 0.0),
                    Vec2::new(-offset, 0.0),
                    Vec2::new(0.0, offset),
                ] {
                    p.text(
                        r.left_center() + d,
                        Align2::LEFT_CENTER,
                        "AERAKI",
                        font.clone(),
                        Color32::from_rgba_unmultiplied(255, 150, 0, alpha),
                    );
                }
            }
            p.text(
                r.left_center(),
                Align2::LEFT_CENTER,
                "AERAKI",
                font,
                Color32::from_rgb(0xFF, 0xE9, 0xC4),
            );
            ui.label(Self::dim(ui, "PHYSICALLY MODELLED WINDS").size(11.0));
            ui.add_space(16.0);
            self.presets.show(ui, &*self.params, None);
            ui.add_space((ui.available_width() - 64.0).max(0.0));
            undo_buttons(ui, &*self.params);
        });
    }

    fn instrument(&mut self, ui: &mut Ui) {
        let p = self.params.clone();
        let instrument = p.instrument.value();
        Module::new("INSTRUMENT").show(ui, |ui| {
            segmented(
                ui,
                &p.instrument,
                &["FLUTE", "RECORDER", "PAN FLUTE", "SHAKUHACHI", "CLARINET", "SAX"],
                AMBER,
                84.0,
            );
            ui.horizontal(|ui| {
                knob(ui, &p.breath, "PRESSURE", AMBER, false);
                knob(ui, &p.embouchure, instrument.embouchure_name(), AMBER, false);
                knob(ui, &p.tone, "TONE", AMBER, false);
                knob(ui, &p.body, "BODY", AMBER, false);
                ui.add_space(8.0);
                ui.vertical(|ui| {
                    ui.add_space(8.0);
                    ui.label(Self::dim(ui, describe(instrument)));
                });
            });
        });
    }

    fn output(&mut self, ui: &mut Ui) {
        let p = self.params.clone();
        let (l, r) = self.meter;
        let breath = self.status.breath();
        Module::new("OUTPUT").show(ui, |ui| {
            ui.set_min_width(ui.available_width() - 4.0);
            ui.horizontal_top(|ui| {
                let w = (ui.available_width() - 150.0).max(140.0);
                // scale the trace up so quiet notes still draw a shape
                let gain = 1.0 / self.scope.iter().fold(0.05f32, |m, x| m.max(x.abs()));
                let trace: Vec<f32> = self.scope.iter().map(|x| x * gain * 0.9).collect();
                ui.add(
                    Scope::new(&trace)
                        .bars(false)
                        .tint(AMBER)
                        .size(Vec2::new(w, 112.0)),
                );
                ui.vertical(|ui| {
                    knob(ui, &p.volume, "VOLUME", AMBER, false);
                });
                let to_meter =
                    |x: f32| ((20.0 * x.max(1e-6).log10() + 48.0) / 54.0).clamp(0.0, 1.0);
                let h = Vec2::new(10.0, 112.0);
                ui.vertical(|ui| {
                    ui.add(Meter::new(breath.clamp(0.0, 1.0)).size(Vec2::new(10.0, 96.0)).segments(14));
                    ui.label(Self::dim(ui, "AIR").size(9.0));
                });
                ui.add(Meter::new(to_meter(l)).size(h).segments(18));
                ui.add(Meter::new(to_meter(r)).size(h).segments(18));
            });
        });
    }

    fn breath(&mut self, ui: &mut Ui) {
        let p = self.params.clone();
        Module::new("BREATH").show(ui, |ui| {
            ui.horizontal(|ui| {
                knob(ui, &p.noise, "NOISE", BRASS, false);
                knob(ui, &p.air, "AIR", BRASS, false);
                knob(ui, &p.chiff, "CHIFF", BRASS, false);
                knob(ui, &p.humanise, "HUMAN", BRASS, false);
            });
            ui.horizontal(|ui| {
                knob(ui, &p.attack, "ATTACK", BRASS, true);
                knob(ui, &p.release, "RELEASE", BRASS, true);
                ui.vertical(|ui| {
                    ui.add_space(10.0);
                    ui.label(Self::dim(ui, "Noise feeds the bore; air is the\nbreath heard around the tone"));
                });
            });
        });
    }

    fn vibrato(&mut self, ui: &mut Ui) {
        let p = self.params.clone();
        let phase = self.status.vibrato();
        Module::new("VIBRATO").show(ui, |ui| {
            ui.add(
                LfoDisplay::new(LfoShape::Sine, phase)
                    .amount(0.15 + 0.85 * p.vibrato_depth.value())
                    .cycles(2.0)
                    .accent(SAGE)
                    .size(Vec2::new(196.0, 76.0)),
            );
            ui.horizontal(|ui| {
                knob(ui, &p.vibrato_rate, "RATE", SAGE, false);
                knob(ui, &p.vibrato_depth, "DEPTH", SAGE, false);
                knob(ui, &p.vibrato_delay, "DELAY", SAGE, true);
            });
        });
    }

    fn space(&mut self, ui: &mut Ui) {
        let p = self.params.clone();
        Module::new("ROOM").show(ui, |ui| {
            ui.set_min_width(ui.available_width() - 4.0);
            ui.horizontal(|ui| {
                knob(ui, &p.reverb, "REVERB", AMBER, false);
                knob(ui, &p.room, "DECAY", AMBER, true);
            });
            ui.label(Self::dim(ui, "A hall around the player"));
        });
    }

    fn playing(&mut self, ui: &mut Ui) {
        let p = self.params.clone();
        Module::new("PLAYING").show(ui, |ui| {
            ui.set_min_width(ui.available_width() - 4.0);
            ui.horizontal(|ui| {
                ui.vertical(|ui| {
                    ui.label(Self::dim(ui, "VOICES"));
                    segmented(ui, &p.mode, &["MONO", "LEGATO", "POLY"], BRICK, 64.0);
                });
                ui.add_space(8.0);
                ui.vertical(|ui| {
                    ui.label(Self::dim(ui, "BREATH FROM"));
                    segmented(
                        ui,
                        &p.expression,
                        &["VELOCITY", "MOD WHEEL", "BREATH CC", "PRESSURE"],
                        BRICK,
                        84.0,
                    );
                });
                ui.add_space(8.0);
                knob(ui, &p.glide, "GLIDE", BRICK, true);
                int_knob(ui, &p.octave, (-2, 2), "OCTAVE", BRICK, &|n| format!("{n:+}"));
                ui.add_space(8.0);
                ui.vertical(|ui| {
                    ui.add_space(6.0);
                    let hint = match p.expression.value() {
                        Expression::Velocity => "Each note blows as hard as it's played",
                        Expression::ModWheel => "The mod wheel is your breath: no wheel, no sound",
                        Expression::Breath => "Blow into a breath controller (CC 2)",
                        Expression::Aftertouch => "Press into the keys to blow",
                    };
                    ui.label(Self::dim(ui, hint));
                    ui.label(Self::dim(ui, "Legato: overlap notes to slur them"));
                });
            });
        });
    }

    fn keys(&mut self, ui: &mut Ui) {
        let wheel_label = if self.params.expression.value() == Expression::ModWheel {
            "BREATH"
        } else {
            "VIB"
        };
        Module::new("")
            .margin(egui::Margin::symmetric(16, 12))
            .show(ui, |ui| {
                ui.set_min_width(ui.available_width() - 4.0);
                ui.horizontal_top(|ui| {
                    let before = self.wheel;
                    ui.add(
                        Wheel::modulation(&mut self.wheel)
                            .label(wheel_label)
                            .size(Vec2::new(28.0, 84.0))
                            .accent(AMBER),
                    );
                    if self.wheel != before {
                        self.send(EventKind::ControlChange {
                            channel: 0,
                            cc: 1,
                            value: self.wheel,
                        });
                    }
                    let width = ui.available_width();
                    let whites =
                        (LOW_KEY..=HIGH_KEY).filter(|n| !crug::is_black(*n)).count() as f32;
                    let (_, events) = Keyboard::new(LOW_KEY..=HIGH_KEY)
                        .held(&self.held)
                        .key_width((width / whites).floor())
                        .height(96.0)
                        .highlight_color(AMBER)
                        .show(ui);
                    for e in events {
                        match e {
                            NoteEvent::On { note, velocity } => self.note(note, Some(velocity)),
                            NoteEvent::Off { note } => self.note(note, None),
                        }
                    }
                });
                let octave = if self.octave == 0 {
                    String::new()
                } else {
                    format!("  (octave {:+})", self.octave)
                };
                let hint = format!(
                    "Play with a MIDI keyboard, the mouse, or A W S E D F T G Y H U J K O L P ;  —  Z / X change octave{octave}"
                );
                let p = ui.painter();
                let at = Pos2::new(ui.min_rect().center().x, ui.cursor().top() + 2.0);
                p.text(
                    at,
                    Align2::CENTER_TOP,
                    hint,
                    FontId::proportional(10.5),
                    crug::theme(ui.ctx()).palette.text_dim,
                );
                ui.add_space(14.0);
            });
    }
}

/// A line about each instrument, under its controls.
pub fn describe(instrument: Instrument) -> &'static str {
    match instrument {
        Instrument::Flute => "Air jet across an open tube.\nBlow harder to overblow.",
        Instrument::Recorder => "A fipple steadies the jet:\npure and even.",
        Instrument::PanFlute => "Stopped pipes blown across\nthe top: hollow and airy.",
        Instrument::Shakuhachi => "Bamboo with a sharp edge:\ndark, breathy, expressive.",
        Instrument::Clarinet => "Single reed, cylindrical\nbore: odd harmonics.",
        Instrument::Saxophone => "Single reed, conical bore:\nevery harmonic, reedy.",
    }
}

/// The editor: the panel in a window or a host's plugin view.
pub fn editor(panel: Panel) -> Box<dyn Editor> {
    let icon = egui::IconData {
        rgba: crate::icon::rgba(256),
        width: 256,
        height: 256,
    };
    EguiEditor::new(SIZE, panel, |ui, panel| panel.show(ui))
        .with_icon(icon)
        .boxed()
}
