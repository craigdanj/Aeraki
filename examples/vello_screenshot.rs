//! Renders the Vello front panel offscreen and saves it as a PNG, with a
//! flute note playing so the scope and meters show it:
//! `cargo run --release --example vello_screenshot -- panel.png`.
//! Optionally loads a factory preset first: `-- panel.png "Smoky Tenor Sax"`.
//! The preset bar and undo buttons are egui and are left out offscreen.

use aeraki::dsp::{Engine, Settings};
use aeraki::params::WindParams;
use aeraki::status::Status;
use aeraki::ui::vello::{Panel, SIZE};
use ichos::params::Params;
use ichos::vello::{Theme, offscreen};
use std::sync::{Arc, Mutex};

fn main() {
    let mut args = std::env::args().skip(1);
    let path = args.next().unwrap_or_else(|| "panel.png".into());
    let preset = args.next();

    let params = Arc::new(WindParams::default());
    if let Some(name) = preset {
        let p = aeraki::factory_presets()
            .into_iter()
            .find(|p| p.name == name)
            .expect("no factory preset with that name");
        let values = p.values(&*params).expect("all ids known");
        for (param, v) in params.list().into_iter().zip(values) {
            param.set_normalized(v);
        }
    }

    // play an A for a second and show the last moments of it
    let status = Arc::new(Status::default());
    let mut engine = Engine::new(48_000.0);
    engine.apply(&Settings {
        instrument: params.instrument.value(),
        ..Settings::default()
    });
    engine.note_on(69, 0.8);
    let (mut l, mut r) = (vec![0.0; 48_000], vec![0.0; 48_000]);
    engine.render(&mut l, &mut r);
    status.record(&l, &r);
    status.set_player(engine.breath(), 0.3);
    status.set_notes(|n| engine.is_key_down(n));

    let (tx, _rx) = ichos::event_queue(16);
    let library = ichos::PresetLibrary::new(
        &<aeraki::Aeraki as ichos::prelude::Plugin>::INFO,
        aeraki::factory_presets(),
    );
    let mut panel = Panel::new(params, status, Arc::new(Mutex::new(tx)), library);
    let shot = offscreen::render(SIZE, 2.0, Theme::vintage(), |ui| panel.draw(ui, false))
        .expect("a GPU to render with");
    shot.save_png(path.as_ref()).expect("write the PNG");
    println!("{path}");
}
