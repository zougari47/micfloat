//! The pill in a window of Windows. A placeholder: a later step replaces it.
//! What the pill looks like is in `src/pill_look.rs`, and what a window for it
//! needs to know in `src/pill_window.rs`.

use std::sync::Arc;

use iced::futures::channel::mpsc::UnboundedReceiver;

use crate::meter::Level;
use crate::pill_motion::Update;
use crate::settings;

/// Shows the pill until the updates end.
pub fn run(
    _updates: UnboundedReceiver<Update>,
    _level: Arc<Level>,
    _chosen: settings::Pill,
    _on_finish: impl Fn() + 'static,
    _on_cancel: impl Fn() + 'static,
) -> Result<bool, String> {
    Err("the pill does not work on Windows yet".into())
}
