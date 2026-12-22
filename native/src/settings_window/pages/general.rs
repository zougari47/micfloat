use iced::Element;

use super::Page;
use crate::settings::Settings;
use crate::settings_window::look::Look;
use crate::settings_window::{Message, widgets};

pub const PAGE: Page = Page {
    name: "General",
    view,
    controls: &[],
};

fn view(_: &Settings, look: Look, _: Option<usize>) -> Element<'static, Message> {
    widgets::page(vec![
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
