//! Aeraki: a physically modelled wind instrument.
//!
//! Each instrument is a digital waveguide: a delay line for the bore, an air
//! jet or a reed that turns the player's breath into oscillation, and the
//! losses of the tube and its open end. Breath noise, a tongued attack,
//! delayed vibrato, slow human drift, body resonance and a room sit around it.
//!
//! The same code runs as a desktop app (`src/main.rs`) and as a CLAP, VST3,
//! LV2 and AU plugin; Ichos provides the formats, audio and MIDI.

pub mod dsp;
pub mod icon;
pub mod params;
pub mod status;
pub mod ui;

use dsp::{Engine, Settings};
use ichos::prelude::*;
use ichos::{EventReceiver, EventSender, event_queue};
use params::WindParams;
use status::Status;
use std::sync::Mutex;

/// Presets that ship with the instrument, embedded at compile time.
const FACTORY_PRESETS: [&str; 14] = [
    include_str!("../presets/concert-flute.ichospreset"),
    include_str!("../presets/breathy-alto-flute.ichospreset"),
    include_str!("../presets/baroque-recorder.ichospreset"),
    include_str!("../presets/tin-whistle.ichospreset"),
    include_str!("../presets/andean-pan-pipes.ichospreset"),
    include_str!("../presets/stopped-pipes-in-a-hall.ichospreset"),
    include_str!("../presets/shakuhachi-meditation.ichospreset"),
    include_str!("../presets/bamboo-in-the-mist.ichospreset"),
    include_str!("../presets/warm-clarinet.ichospreset"),
    include_str!("../presets/bass-clarinet.ichospreset"),
    include_str!("../presets/smoky-tenor-sax.ichospreset"),
    include_str!("../presets/bright-soprano-sax.ichospreset"),
    include_str!("../presets/woodwind-section.ichospreset"),
    include_str!("../presets/breath-controller.ichospreset"),
];

/// The factory presets, parsed.
pub fn factory_presets() -> Vec<ichos::Preset> {
    FACTORY_PRESETS
        .iter()
        .map(|text| ichos::Preset::parse(text).expect("factory presets are valid"))
        .collect()
}

#[derive(Debug)]
pub struct Aeraki {
    params: Arc<WindParams>,
    engine: Engine,
    /// Notes from the on-screen keyboard. The GUI end is shared because hosts
    /// may close and reopen the editor; only the GUI thread locks it.
    keyboard_tx: Arc<Mutex<EventSender>>,
    keyboard_rx: EventReceiver,
    /// Levels, the scope, breath, vibrato and held notes for the panel.
    status: Arc<Status>,
}

impl Default for Aeraki {
    fn default() -> Self {
        let (tx, rx) = event_queue(512);
        Self {
            params: Arc::new(WindParams::default()),
            engine: Engine::new(48_000.0),
            keyboard_tx: Arc::new(Mutex::new(tx)),
            keyboard_rx: rx,
            status: Arc::new(Status::default()),
        }
    }
}

impl Aeraki {
    fn settings(&self) -> Settings {
        let p = &*self.params;
        Settings {
            instrument: p.instrument.value(),
            breath: p.breath.value(),
            embouchure: p.embouchure.value(),
            tone: p.tone.value(),
            body: p.body.value(),
            noise: p.noise.value(),
            air: p.air.value(),
            chiff: p.chiff.value(),
            humanise: p.humanise.value(),
            attack: p.attack.value(),
            release: p.release.value(),
            vibrato_rate: p.vibrato_rate.value(),
            vibrato_depth: p.vibrato_depth.value(),
            vibrato_delay: p.vibrato_delay.value(),
            mode: p.mode.value(),
            expression: p.expression.value(),
            glide: p.glide.value(),
            octave: p.octave.value().clamp(-2, 2),
            reverb: p.reverb.value(),
            room: p.room.value(),
            volume: ichos::dsp::db_to_gain(p.volume.value()),
        }
    }
}

impl Plugin for Aeraki {
    const INFO: PluginInfo = PluginInfo {
        name: "Aeraki",
        vendor: "Aeraki",
        id: "audio.aeraki.wind",
        version: env!("CARGO_PKG_VERSION"),
        ..PluginInfo::instrument()
    };
    type Params = WindParams;

    fn params(&self) -> Arc<WindParams> {
        self.params.clone()
    }

    fn factory_presets() -> Vec<ichos::Preset> {
        factory_presets()
    }

    fn prepare(&mut self, config: &ProcessConfig) -> bool {
        self.engine.set_sample_rate(config.sample_rate as f32);
        true
    }

    fn reset(&mut self) {
        let s = self.settings();
        self.engine.apply(&s);
        self.engine.reset();
    }

    fn process(
        &mut self,
        buffer: &mut Buffer<'_, '_>,
        context: &mut ProcessContext<'_>,
    ) -> ProcessStatus {
        while let Some(kind) = self.keyboard_rx.try_recv() {
            self.engine.handle(&kind);
        }
        let s = self.settings();
        self.engine.apply(&s);

        let frames = buffer.frames();
        let mut channels = buffer.channels_mut();
        let (Some(left), Some(right)) = (channels.next(), channels.next()) else {
            return ProcessStatus::Error("Aeraki needs a stereo output");
        };
        let (left, right) = (&mut left[..frames], &mut right[..frames]);
        // render up to each event, then apply it: sample-accurate notes
        let mut start = 0;
        for event in context.events {
            let at = (event.time as usize).min(frames);
            if at > start {
                self.engine.render(&mut left[start..at], &mut right[start..at]);
                start = at;
            }
            self.engine.handle(&event.kind);
        }
        if start < frames {
            self.engine.render(&mut left[start..], &mut right[start..]);
        }
        // let the host know which notes have finished (CLAP note ends)
        self.engine
            .take_note_ends(context.output_events, frames.saturating_sub(1) as u32);
        self.status.record(left, right);
        self.status
            .set_player(self.engine.breath(), self.engine.vibrato());
        let engine = &self.engine;
        self.status.set_notes(|n| engine.is_key_down(n));
        if self.engine.is_active() {
            ProcessStatus::Normal
        } else {
            ProcessStatus::Sleep
        }
    }

    fn editor(&mut self) -> Option<Box<dyn Editor>> {
        let library = ichos::PresetLibrary::new(&Self::INFO, Self::factory_presets());
        Some(ui::editor(ui::Panel::new(
            self.params.clone(),
            self.status.clone(),
            self.keyboard_tx.clone(),
            library,
        )))
    }
}

ichos::clap::export_clap!(Aeraki);
ichos::vst3::export_vst3!(Aeraki);
ichos::lv2::export_lv2!(Aeraki);
