use iced::Element;

use super::{Context, Page};
use crate::settings::Transcription;
use crate::settings_window::{Message, widgets};

pub const PAGE: Page = Page {
    name: "About",
    view,
    controls: |_| Vec::new(),
    arrows: super::no_arrows,
    fields: &[],
    before_fields: 0,
};

fn view(context: &Context) -> Element<'static, Message> {
    let look = context.look;
    let about = match context.settings.transcription {
        Transcription::Offline => {
            "Speak, and the words are pasted where you were typing. \
             Your voice stays on this computer."
        }
        Transcription::Online => {
            "Speak, and the words are pasted where you were typing. \
             You chose Online: your voice is sent to Speechmatics."
        }
    };
    widgets::page(vec![
        widgets::card(
            look,
            vec![
                widgets::note_row(look, "MicFloat", about),
                widgets::fact_row(look, "Version", env!("CARGO_PKG_VERSION")),
                widgets::fact_row(look, "Licence", "MIT"),
            ],
        ),
        widgets::heading(look, "Made with"),
        widgets::card(
            look,
            vec![
                widgets::fact_row(look, "Speech recognition", "sherpa-onnx"),
                widgets::fact_row(look, "Voice detection", "Silero VAD"),
                widgets::fact_row(look, "Interface", "iced"),
            ],
        ),
    ])
}
