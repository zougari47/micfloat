use iced::Element;

use super::Page;
use crate::settings::Settings;
use crate::settings_window::look::Look;
use crate::settings_window::{Message, widgets};

pub const PAGE: Page = Page {
    name: "General",
    view,
    controls: &[toggle_paste],
};

fn toggle_paste(settings: &mut Settings) {
    settings.paste_automatically = !settings.paste_automatically;
}

fn view(settings: &Settings, look: Look, focus: Option<usize>) -> Element<'static, Message> {
    widgets::page(vec![
        widgets::heading(look, "Dictation"),
        widgets::card(
            look,
            vec![widgets::switch_row(
                look,
                "Paste automatically",
                "Puts the text straight into the app you are using. \
                 When off, the text is only copied.",
                settings.paste_automatically,
                focus == Some(0),
                toggle_paste,
            )],
        ),
        widgets::heading(look, "Shortcut"),
        widgets::card(
            look,
            vec![widgets::note_row(
                look,
                "Dictate from anywhere",
                "In System Settings, open Keyboard \u{203a} Shortcuts, add MicFloat and \
                 give \u{201c}Start dictation\u{201d} a key. Press it to start talking and \
                 again when you are done.",
            )],
        ),
    ])
}
