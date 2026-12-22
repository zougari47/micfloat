//! The pages of the Settings window. To add one: write its file, name it
//! here and put it in `ALL`.

mod about;
mod general;
mod models;

use iced::Element;

use super::Message;
use super::library::Library;
use super::look::Look;
use crate::settings::Settings;

pub struct Page {
    /// Shown in the sidebar and as the title.
    pub name: &'static str,
    /// Builds what is under the title.
    pub view: fn(&Context) -> Element<'static, Message>,
    /// What Enter does on each control that Tab stops at, in that order.
    pub controls: fn(&Context) -> Vec<Message>,
}

/// What a page is drawn from.
pub struct Context<'a> {
    pub settings: &'a Settings,
    pub library: &'a Library,
    pub look: Look,
    /// Which of the page's controls the keyboard is on.
    pub focus: Option<usize>,
}

/// In the order of the sidebar.
pub const ALL: &[Page] = &[general::PAGE, models::PAGE, about::PAGE];

/// The place in `ALL` of the page with this name, in small or big letters.
pub fn find(name: &str) -> Option<usize> {
    ALL.iter().position(|page| page.name.eq_ignore_ascii_case(name))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pages_are_found_by_name() {
        assert_eq!(find("general"), Some(0));
        assert_eq!(find("models"), Some(1));
        assert_eq!(find("Models"), Some(1));
        assert_eq!(find(""), None);
        assert_eq!(find("model"), None);
    }
}
