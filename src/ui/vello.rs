//! The front panel, drawn with Vello on Ichos's vintage theme: brushed
//! gunmetal and walnut, bakelite knobs, amber lamps. The scope, the
//! vibrato display and the keyboard are drawn here with the painter; the
//! preset bar and undo buttons are egui, drawn over the scene.

use super::classic::describe;
use crate::dsp::Expression;
use crate::params::WindParams;
use crate::status::{SCOPE_LEN, Status};
use ichos::gui::{PresetBar, undo_buttons};
use ichos::params::Param;
use ichos::prelude::*;
use ichos::vello::egui::{self, Key};
use ichos::vello::{
    Align2, Chassis, Color32, Fader, Knob, Meter, Module, Pos2, Rect, Stroke, Theme, Ui, Vec2,
    VelloEditor, WindowIcon, caption, layout, paint,
};
use ichos::{EventSender, PresetLibrary};
use std::f32::consts::TAU;
use std::sync::Mutex;

/// The panel's size; the window scales it as a whole.
pub const SIZE: (u32, u32) = (1120, 820);

/// Accents from the vintage palette: amber for the instrument and its
/// output, brass for the breath, sage for the vibrato, brick for playing.
const AMBER: Color32 = Color32::from_rgb(0xFF, 0x96, 0x00);
const BRASS: Color32 = Color32::from_rgb(0xC6, 0x9F, 0x60);
const SAGE: Color32 = Color32::from_rgb(120, 168, 146);
const BRICK: Color32 = Color32::from_rgb(214, 86, 58);
const CREAM: Color32 = Color32::from_rgb(0xFF, 0xE9, 0xC4);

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

fn is_black(note: u8) -> bool {
    matches!(note % 12, 1 | 3 | 6 | 8 | 10)
}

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
    /// The note the mouse is holding on the keyboard.
    mouse_note: Option<u8>,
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
            scope: Vec::with_capacity(SCOPE_LEN),
            typing: Vec::new(),
            octave: 0,
            mouse_note: None,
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

    /// Draws the panel in an editor's frame, with its egui parts.
    pub fn show(&mut self, ui: &mut Ui<'_>) {
        self.draw(ui, true);
    }

    /// Draws the panel. `with_egui` is false offscreen (screenshots), where
    /// there's no egui overlay: no preset bar, undo buttons or computer keys.
    pub fn draw(&mut self, ui: &mut Ui<'_>, with_egui: bool) {
        if with_egui {
            self.computer_keys(ui);
        }
        self.status.held(&mut self.held);
        self.status.scope(&mut self.scope);
        let peaks = self.status.take_peaks();
        let fall = 0.9;
        self.meter = (
            peaks.0.max(self.meter.0 * fall),
            peaks.1.max(self.meter.1 * fall),
        );

        let inside = Chassis::new().margin(16.0).radius(14.0).show(ui, ui.rect());
        let (header, rest) = layout::split_top(inside, 34.0, 10.0);
        let (row1, rest) = layout::split_top(rest, 196.0, 12.0);
        let (row2, rest) = layout::split_top(rest, 212.0, 12.0);
        let (row3, keys) = layout::split_top(rest, 112.0, 12.0);

        self.header(ui, header, with_egui);
        let (instrument, output) = layout::split_left(row1, 600.0, 12.0);
        self.instrument(ui, instrument);
        self.output(ui, output);
        let cols = layout::columns_weighted(row2, &[430.0, 300.0, 330.0], 12.0);
        self.breath(ui, cols[0]);
        self.vibrato(ui, cols[1]);
        self.room(ui, cols[2]);
        self.playing(ui, row3);
        self.keys(ui, keys);
    }

    /// Plays notes from the computer keyboard (A W S E D … ;), Z and X
    /// changing octave. Not while a text field has the keyboard.
    fn computer_keys(&mut self, ui: &Ui<'_>) {
        let ctx = ui.egui();
        if ctx.egui_wants_keyboard_input() {
            return;
        }
        let events = ctx.input(|i| i.events.clone());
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

    fn dim(ui: &Ui<'_>, size: f32) -> ichos::vello::TextStyle {
        let theme = ui.theme();
        theme
            .typography
            .label()
            .size(size)
            .weight(500.0)
            .color(theme.palette.text_dim)
    }

    fn header(&mut self, ui: &mut Ui<'_>, rect: Rect, with_egui: bool) {
        let title = ui.theme().typography.heading(1.0).size(28.0).weight(600.0);
        let at = rect.left_center() + Vec2::new(4.0, 0.0);
        // a lamp-lit glow under the lettering
        let glow = ui.text_size("AERAKI", &title);
        ui.painter().soft_rect(
            Rect::from_min_size(at - Vec2::new(4.0, glow.y * 0.3), Vec2::new(glow.x + 8.0, glow.y * 0.6)),
            8.0,
            paint::alpha(AMBER, 0.22),
            14.0,
        );
        let r = ui.text(at, Align2::LEFT_CENTER, "AERAKI", &title.color(CREAM));
        let sub = Self::dim(ui, 11.0).weight(650.0);
        ui.text(
            Pos2::new(r.right() + 14.0, rect.center().y + 2.0),
            Align2::LEFT_CENTER,
            "PHYSICALLY MODELLED WINDS",
            &sub,
        );
        if with_egui {
            let (_, bar) = layout::split_left(rect, 340.0, 0.0);
            let (presets, undo) = layout::split_right(bar, 120.0, 12.0);
            let presets = Rect::from_min_size(presets.left_center() - Vec2::new(0.0, 11.0), Vec2::new(presets.width().min(520.0), 22.0));
            let undo = Rect::from_min_size(undo.left_center() - Vec2::new(0.0, 11.0), Vec2::new(undo.width(), 22.0));
            let Self { params, presets: bar, .. } = self;
            ui.egui_in("presets", presets, |ui| bar.show(ui, &**params, None));
            ui.egui_in("undo", undo, |ui| undo_buttons(ui, &**params));
        }
    }

    fn instrument(&mut self, ui: &mut Ui<'_>, rect: Rect) {
        let p = self.params.clone();
        let instrument = p.instrument.value();
        let body = Module::new("INSTRUMENT").show(ui, rect).body;
        let (choice, rest) = layout::split_top(body, 30.0, 12.0);
        ui.segmented(&p.instrument, choice);
        ui.tooltip(choice, "Each instrument is its own physical model: a different tube, mouthpiece and body");
        let (knobs, text) = layout::split_left(rest, 372.0, 14.0);
        let cells = layout::columns(knobs, 4, 8.0);
        Knob::new(&p.breath).diameter(58.0).label("PRESSURE").tooltip("How hard the player blows. More pressure is louder and brighter; too much overblows into the next register").accent(AMBER).show_labelled(ui, cells[0]);
        Knob::new(&p.embouchure)
            .diameter(58.0).label(instrument.embouchure_name())
            .tooltip(match instrument.embouchure_name() {
                "REED" => "How tightly the lips hold the reed: looser is fuller and flatter, tighter is brighter",
                _ => "The lips' shape over the hole: a tighter jet is brighter and climbs to higher registers",
            })
            .accent(AMBER)
            .show_labelled(ui, cells[1]);
        Knob::new(&p.tone).diameter(58.0).label("TONE").tooltip("Darker to brighter: how much of the top the tube keeps").accent(AMBER).show_labelled(ui, cells[2]);
        Knob::new(&p.body).diameter(58.0).label("BODY").tooltip("How strongly the instrument's wooden or brass body resonates").accent(AMBER).show_labelled(ui, cells[3]);
        let style = Self::dim(ui, 12.0);
        let name = p.instrument.format_normalized(p.instrument.normalized()).to_uppercase();
        let heading = ui.theme().typography.label().size(13.0).color(BRASS);
        let top = text.left_top() + Vec2::new(0.0, 14.0);
        ui.text(top, Align2::LEFT_TOP, &name, &heading);
        for (i, line) in describe(instrument).lines().enumerate() {
            ui.text(top + Vec2::new(0.0, 24.0 + 17.0 * i as f32), Align2::LEFT_TOP, line, &style);
        }
    }

    fn output(&mut self, ui: &mut Ui<'_>, rect: Rect) {
        let p = self.params.clone();
        let body = Module::new("OUTPUT").show(ui, rect).body;
        let (screen, controls) = layout::split_right(body, 150.0, 14.0);
        self.scope(ui, screen);

        let (knob, meters) = layout::split_left(controls, 72.0, 6.0);
        Knob::new(&p.volume).diameter(56.0).label("VOLUME").tooltip("Output level").accent(AMBER).show_labelled(ui, knob);
        let cols = layout::columns(meters, 3, 8.0);
        let (bars, labels): (Vec<_>, Vec<_>) = cols
            .iter()
            .map(|c| layout::split_bottom(*c, 14.0, 4.0))
            .unzip();
        let to_db = |x: f32| 20.0 * x.max(1e-6).log10();
        Meter::new(self.status.breath().clamp(0.0, 1.0))
            .segments(14)
            .show(ui, bars[0]);
        Meter::db(to_db(self.meter.0), -48.0).segments(18).show(ui, bars[1]);
        Meter::db(to_db(self.meter.1), -48.0).segments(18).show(ui, bars[2]);
        for (label, text) in labels.iter().zip(["AIR", "L", "R"]) {
            caption(ui, label.center(), Align2::CENTER_CENTER, text);
        }
    }

    /// The output waveform on a lamp-lit screen.
    fn scope(&mut self, ui: &mut Ui<'_>, rect: Rect) {
        let pal = ui.theme().palette.clone();
        let mut p = ui.painter();
        p.rrect_gradient(rect, 8.0, paint::mix(pal.screen, AMBER, 0.10), pal.screen);
        p.inner_shadow(rect, 8.0, 0.9);
        let inner = layout::inset(rect, 10.0);
        for i in 1..4 {
            let y = inner.top() + inner.height() * i as f32 / 4.0;
            p.line_segment([Pos2::new(inner.left(), y), Pos2::new(inner.right(), y)], Stroke::new(1.0, paint::alpha(pal.grid, 0.6)));
        }
        for i in 1..8 {
            let x = inner.left() + inner.width() * i as f32 / 8.0;
            p.line_segment([Pos2::new(x, inner.top()), Pos2::new(x, inner.bottom())], Stroke::new(1.0, paint::alpha(pal.grid, 0.35)));
        }
        // scale the trace up so quiet notes still draw a shape
        let gain = 0.9 / self.scope.iter().fold(0.05f32, |m, x| m.max(x.abs()));
        let n = self.scope.len().max(2);
        let points: Vec<Pos2> = self
            .scope
            .iter()
            .enumerate()
            .map(|(i, v)| {
                Pos2::new(
                    inner.left() + inner.width() * i as f32 / (n - 1) as f32,
                    inner.center().y - v * gain * inner.height() * 0.5,
                )
            })
            .collect();
        if points.len() >= 2 {
            p.glow_curve(&points, 1.6, AMBER, 1.0);
        } else {
            p.glow_line(inner.left_center(), inner.right_center(), 1.6, AMBER, 1.0);
        }
        p.rect_stroke(rect, 8.0, Stroke::new(1.0, paint::alpha(BRASS, 0.35)));
    }

    fn breath(&mut self, ui: &mut Ui<'_>, rect: Rect) {
        let p = self.params.clone();
        let body = Module::new("BREATH").show(ui, rect).body;
        let rows = layout::rows(body, 2, 8.0);
        let top = layout::columns(rows[0], 4, 8.0);
        Knob::new(&p.noise).diameter(44.0).label("NOISE").tooltip("Breath noise fed into the tube, coloured by it").accent(BRASS).show_labelled(ui, top[0]);
        Knob::new(&p.air).diameter(44.0).label("AIR").tooltip("Breath heard around the tone, outside the tube").accent(BRASS).show_labelled(ui, top[1]);
        Knob::new(&p.chiff).diameter(44.0).label("CHIFF").tooltip("The puff or tongued click at the start of each note").accent(BRASS).show_labelled(ui, top[2]);
        Knob::new(&p.humanise).diameter(44.0).label("HUMAN").tooltip("Small, slow drifts in pitch and breath, as a real player has").accent(BRASS).show_labelled(ui, top[3]);
        let bottom = layout::columns(rows[1], 4, 8.0);
        Knob::new(&p.attack).diameter(44.0).label("ATTACK").tooltip("How quickly the breath swells in at the start of a note").accent(BRASS).show_labelled(ui, bottom[0]);
        Knob::new(&p.release).diameter(44.0).label("RELEASE").tooltip("How quickly the breath dies away after a note").accent(BRASS).show_labelled(ui, bottom[1]);
        let note = Rect::from_min_max(bottom[2].min, bottom[3].max);
        let style = Self::dim(ui, 11.5);
        let at = note.left_center() + Vec2::new(6.0, -9.0);
        ui.text(at, Align2::LEFT_CENTER, "Noise feeds the bore;", &style);
        ui.text(at + Vec2::new(0.0, 17.0), Align2::LEFT_CENTER, "air is heard around it", &style);
    }

    fn vibrato(&mut self, ui: &mut Ui<'_>, rect: Rect) {
        let p = self.params.clone();
        let body = Module::new("VIBRATO").show(ui, rect).body;
        let (screen, knobs) = layout::split_top(body, 66.0, 8.0);
        self.vibrato_screen(ui, screen);
        let cells = layout::columns(knobs, 3, 8.0);
        Knob::new(&p.vibrato_rate).diameter(44.0).label("RATE").tooltip("Vibrato speed").accent(SAGE).show_labelled(ui, cells[0]);
        Knob::new(&p.vibrato_depth).diameter(44.0).label("DEPTH").tooltip("How wide the vibrato swings").accent(SAGE).show_labelled(ui, cells[1]);
        Knob::new(&p.vibrato_delay).diameter(44.0).label("DELAY").tooltip("How long a held note waits before its vibrato fades in").accent(SAGE).show_labelled(ui, cells[2]);
    }

    /// Two cycles of the vibrato, scaled by its depth, with a dot where the
    /// newest note's vibrato is now.
    fn vibrato_screen(&mut self, ui: &mut Ui<'_>, rect: Rect) {
        let pal = ui.theme().palette.clone();
        let depth = 0.15 + 0.85 * self.params.vibrato_depth.value();
        let phase = self.status.vibrato();
        let mut p = ui.painter();
        p.rrect_gradient(rect, 8.0, paint::mix(pal.screen, SAGE, 0.06), pal.screen);
        p.inner_shadow(rect, 8.0, 0.9);
        let inner = layout::inset(rect, 10.0);
        let mid = inner.center().y;
        p.line_segment([Pos2::new(inner.left(), mid), Pos2::new(inner.right(), mid)], Stroke::new(1.0, paint::alpha(pal.grid, 0.6)));
        let wave = |t: f32| Pos2::new(inner.left() + inner.width() * t, mid - (t * 2.0 * TAU).sin() * depth * inner.height() * 0.45);
        let points: Vec<Pos2> = (0..=96).map(|i| wave(i as f32 / 96.0)).collect();
        p.glow_curve(&points, 1.6, SAGE, 0.8);
        let dot = wave(phase * 0.5);
        p.soft_circle(dot, 5.0, paint::alpha(SAGE, 0.5), 6.0);
        p.circle_filled(dot, 3.2, Color32::from_rgb(0xE8, 0xF6, 0xEE));
    }

    fn room(&mut self, ui: &mut Ui<'_>, rect: Rect) {
        let p = self.params.clone();
        let body = Module::new("ROOM").show(ui, rect).body;
        let (knobs, note) = layout::split_bottom(body, 24.0, 4.0);
        let knobs = Rect::from_center_size(knobs.center(), Vec2::new(knobs.width().min(220.0), knobs.height().min(110.0)));
        let cells = layout::columns(knobs, 2, 12.0);
        Knob::new(&p.reverb).diameter(56.0).label("REVERB").tooltip("How much of the hall you hear").accent(AMBER).show_labelled(ui, cells[0]);
        Knob::new(&p.room).diameter(56.0).label("DECAY").tooltip("How long the hall rings on").accent(AMBER).show_labelled(ui, cells[1]);
        let style = Self::dim(ui, 11.5);
        ui.text(note.center(), Align2::CENTER_CENTER, "A hall around the player", &style);
    }

    fn playing(&mut self, ui: &mut Ui<'_>, rect: Rect) {
        let p = self.params.clone();
        let body = Module::new("PLAYING").show(ui, rect).body;
        let cols = layout::columns_weighted(body, &[230.0, 380.0, 150.0, 290.0], 18.0);
        for (col, param, title) in [
            (cols[0], &p.mode as &dyn Param, "VOICES"),
            (cols[1], &p.expression as &dyn Param, "BREATH FROM"),
        ] {
            let (label, control) = layout::split_top(col, 14.0, 6.0);
            let control = Rect::from_min_size(control.min, Vec2::new(control.width(), 28.0));
            caption(ui, label.left_center(), Align2::LEFT_CENTER, title);
            ui.segmented(param, control);
            ui.tooltip(
                control,
                if title == "VOICES" {
                    "Mono: one note at a time. Legato: overlapping notes slur without a new attack. Poly: chords"
                } else {
                    "What sets how hard each note blows"
                },
            );
        }
        let knobs = layout::columns(cols[2], 2, 6.0);
        Knob::new(&p.glide).diameter(40.0).label("GLIDE").tooltip("How long one note slides into the next when you play legato").accent(BRICK).show_labelled(ui, knobs[0]);
        Knob::new(&p.octave).diameter(40.0).label("OCTAVE").tooltip("Shifts everything you play up or down by octaves").accent(BRICK).show_labelled(ui, knobs[1]);
        let hint = match p.expression.value() {
            Expression::Velocity => "Each note blows as hard as it's played",
            Expression::ModWheel => "The mod wheel is your breath: no wheel, no sound",
            Expression::Breath => "Blow into a breath controller (CC 2)",
            Expression::Aftertouch => "Press into the keys to blow",
        };
        let style = Self::dim(ui, 11.5);
        let at = cols[3].left_center() + Vec2::new(0.0, -9.0);
        ui.text(at, Align2::LEFT_CENTER, hint, &style);
        ui.text(at + Vec2::new(0.0, 18.0), Align2::LEFT_CENTER, "Legato: overlap notes to slur them", &style);
    }

    fn keys(&mut self, ui: &mut Ui<'_>, rect: Rect) {
        let body = Module::new("").show(ui, rect).body;
        let (keys, hint) = layout::split_bottom(body, 14.0, 6.0);
        let (wheel, keys) = layout::split_left(keys, 34.0, 12.0);
        let breath = self.params.expression.value() == Expression::ModWheel;
        let before = self.wheel;
        Fader::value(&mut self.wheel, 0.0..=1.0)
            .label(if breath { "BREATH" } else { "VIB" })
            .accent(AMBER)
            .tooltip(if breath {
                "Your breath: no wheel, no sound (sends the mod wheel, CC 1)"
            } else {
                "Vibrato depth (sends the mod wheel, CC 1)"
            })
            .show(ui, wheel);
        if self.wheel != before {
            self.send(EventKind::ControlChange {
                channel: 0,
                cc: 1,
                value: self.wheel,
            });
        }
        self.keyboard(ui, keys);
        let octave = if self.octave == 0 {
            String::new()
        } else {
            format!("  (octave {:+})", self.octave)
        };
        let text = format!(
            "Play with a MIDI keyboard, the mouse, or A W S E D F T G Y H U J K O L P ;  —  Z / X change octave{octave}"
        );
        let style = Self::dim(ui, 11.0);
        ui.text(hint.center(), Align2::CENTER_CENTER, &text, &style);
    }

    /// Where each key is: white keys side by side, black keys over them.
    fn key_rects(rect: Rect) -> Vec<(u8, Rect)> {
        let whites = (LOW_KEY..=HIGH_KEY).filter(|n| !is_black(*n)).count() as f32;
        let w = rect.width() / whites;
        let mut out = Vec::new();
        let mut x = rect.left();
        for note in LOW_KEY..=HIGH_KEY {
            if is_black(note) {
                let bw = w * 0.62;
                out.push((
                    note,
                    Rect::from_min_size(Pos2::new(x - bw * 0.5, rect.top()), Vec2::new(bw, rect.height() * 0.62)),
                ));
            } else {
                out.push((note, Rect::from_min_size(Pos2::new(x, rect.top()), Vec2::new(w, rect.height()))));
                x += w;
            }
        }
        out
    }

    /// The key under `pos`: black keys first, since they sit on top.
    fn key_at(rects: &[(u8, Rect)], pos: Pos2) -> Option<u8> {
        rects
            .iter()
            .filter(|(n, _)| is_black(*n))
            .chain(rects.iter().filter(|(n, _)| !is_black(*n)))
            .find(|(_, r)| r.contains(pos))
            .map(|(n, _)| *n)
    }

    fn keyboard(&mut self, ui: &mut Ui<'_>, rect: Rect) {
        let rects = Self::key_rects(rect);
        let input = ui.input().clone();
        // the mouse plays: lower on the key is louder, and dragging glides
        // from key to key
        let velocity = |pos: Pos2| (0.35 + 0.6 * ((pos.y - rect.top()) / rect.height())).clamp(0.2, 1.0);
        if let Some(pos) = input.pressed {
            if let Some(note) = Self::key_at(&rects, pos) {
                self.note(note, Some(velocity(pos)));
                self.mouse_note = Some(note);
            }
        } else if let (Some(held), true, Some(pos)) = (self.mouse_note, input.primary_down, input.pointer) {
            if let Some(note) = Self::key_at(&rects, pos).filter(|n| *n != held) {
                self.note(note, Some(velocity(pos)));
                self.note(held, None);
                self.mouse_note = Some(note);
            }
        }
        if (input.released || !input.primary_down) && let Some(note) = self.mouse_note.take() {
            self.note(note, None);
        }

        let label = ui.theme().typography.scale().size(9.5).color(Color32::from_rgb(120, 108, 90));
        let held = |n: u8| self.held.contains(&n) || self.mouse_note == Some(n);
        {
            let mut p = ui.painter();
            p.soft_rect(rect.translate(Vec2::new(0.0, 3.0)), 4.0, Color32::from_black_alpha(140), 8.0);
            for (note, r) in rects.iter().filter(|(n, _)| !is_black(*n)) {
                let r = r.shrink2(Vec2::new(0.6, 0.0));
                let (top, bottom) = if held(*note) {
                    (Color32::from_rgb(0xFF, 0xD8, 0x9A), Color32::from_rgb(0xF2, 0xA8, 0x40))
                } else {
                    (Color32::from_rgb(0xF4, 0xEC, 0xDA), Color32::from_rgb(0xD6, 0xCB, 0xB2))
                };
                p.rrect_gradient(r, 3.0, top, bottom);
                p.rect_stroke(r, 3.0, Stroke::new(1.0, Color32::from_black_alpha(90)));
            }
            // a felt strip along the top
            let felt = Rect::from_min_size(rect.min, Vec2::new(rect.width(), 4.0));
            p.rect_filled(felt, 1.0, Color32::from_rgb(0x6A, 0x1E, 0x18));
            for (note, r) in rects.iter().filter(|(n, _)| is_black(*n)) {
                p.soft_rect(r.translate(Vec2::new(1.5, 2.5)), 3.0, Color32::from_black_alpha(120), 4.0);
                let (top, bottom) = if held(*note) {
                    (Color32::from_rgb(0xD9, 0x86, 0x20), Color32::from_rgb(0x8A, 0x4A, 0x0C))
                } else {
                    (Color32::from_rgb(0x3A, 0x36, 0x32), Color32::from_rgb(0x12, 0x11, 0x10))
                };
                p.rrect_gradient(*r, 3.0, top, bottom);
                // a sheen on the front edge
                let lip = Rect::from_min_max(Pos2::new(r.left() + 2.0, r.bottom() - 7.0), Pos2::new(r.right() - 2.0, r.bottom() - 2.0));
                p.rect_filled(lip, 2.0, Color32::from_white_alpha(22));
            }
        }
        for (note, r) in &rects {
            if note % 12 == 0 {
                let name = format!("C{}", *note as i32 / 12 - 1);
                ui.text(Pos2::new(r.center().x, r.bottom() - 9.0), Align2::CENTER_CENTER, &name, &label);
            }
        }
    }
}

/// The Vello editor, scaling as a whole when the window is resized.
pub fn editor(panel: Panel) -> VelloEditor<Panel> {
    VelloEditor::new(SIZE, panel, |ui, panel| panel.show(ui))
        .with_theme(Theme::vintage())
        .with_icon(WindowIcon {
            rgba: crate::icon::rgba(256),
            width: 256,
            height: 256,
        })
        .with_scaling(0.6)
}
