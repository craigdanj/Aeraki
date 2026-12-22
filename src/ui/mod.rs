//! The front panel. It's drawn with Vello ([`vello`]): vector graphics on
//! the GPU, on Ichos's vintage theme. Where Vello can't run (no usable GPU,
//! or the environment variable `ICHOS_GUI=egui`), the crug panel in
//! [`classic`] opens instead.

pub mod classic;
pub mod controls;
pub mod vello;

use crate::params::WindParams;
use crate::status::Status;
use ichos::prelude::*;
use ichos::{EventSender, PresetLibrary};
use std::sync::Mutex;

/// The editor: the Vello panel, with the crug panel as its fallback.
pub fn editor(
    params: Arc<WindParams>,
    status: Arc<Status>,
    tx: Arc<Mutex<EventSender>>,
    library: impl Fn() -> PresetLibrary,
) -> Box<dyn Editor> {
    let fallback = classic::editor(classic::Panel::new(
        params.clone(),
        status.clone(),
        tx.clone(),
        library(),
    ));
    vello::editor(vello::Panel::new(params, status, tx, library()))
        .with_fallback(fallback)
        .boxed()
}
