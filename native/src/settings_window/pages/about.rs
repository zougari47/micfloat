use iced::Element;

use super::Page;
use crate::settings::Settings;
use crate::settings_window::look::Look;
use crate::settings_window::{Message, widgets};

pub const PAGE: Page = Page {
    name: "About",
    view,
    controls: &[],
};

fn view(_: &Settings, look: Look, _: Option<usize>) -> Element<'static, Message> {
    widgets::page(vec![
        widgets::card(
            look,
            vec![
                widgets::note_row(
                    look,
                    "MicFloat",
                    "Speak, and the words are pasted where you were typing. \
                     Your voice stays on this computer.",
                ),
                widgets::fact_row(look, "Version", env!("CARGO_PKG_VERSION")),
                widgets::fact_row(look, "Licence", "MIT"),
            ],
        ),
        widgets::heading(look, "Made with"),
        widgets::card(
            look,
            vec![
                widgets::fact_row(look, "Speech recognition", "Moonshine, run by sherpa-onnx"),
                widgets::fact_row(look, "Voice detection", "Silero VAD"),
                widgets::fact_row(look, "Interface", "iced"),
            ],
        ),
    ])
}
