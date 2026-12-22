//! The pages of the Settings window. To add one: write its file, name it
//! here and put it in `ALL`.

mod about;
mod general;

use iced::Element;

use super::Message;
use super::look::Look;
use crate::settings::Settings;

pub struct Page {
    /// Shown in the sidebar and as the title.
    pub name: &'static str,
    /// Builds what is under the title. The number tells which of `controls`
    /// the keyboard is on.
    pub view: fn(&Settings, Look, Option<usize>) -> Element<'static, Message>,
    /// What Enter does to each control that Tab stops at, in that order.
    pub controls: &'static [fn(&mut Settings)],
}

/// In the order of the sidebar.
pub const ALL: &[Page] = &[general::PAGE, about::PAGE];
