use iced::Element;

use super::{Context, Page};
use crate::settings::Settings;
use crate::settings_window::{Message, widgets};

pub const PAGE: Page = Page {
    name: "General",
    view,
    controls: |_| vec![Message::Change(toggle_paste)],
    fields: &[],
    before_fields: 0,
};

fn toggle_paste(settings: &mut Settings) {
    settings.paste_automatically = !settings.paste_automatically;
}

fn view(context: &Context) -> Element<'static, Message> {
    let look = context.look;
    widgets::page(vec![
        widgets::heading(look, "Dictation"),
        widgets::card(
            look,
            vec![widgets::switch_row(
                look,
                "Paste automatically",
                "Puts the text straight into the app you are using. \
                 When off, the text is only copied.",
                context.settings.paste_automatically,
                context.focus == Some(0),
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
