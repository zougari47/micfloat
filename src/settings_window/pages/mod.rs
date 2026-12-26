//! The pages of the Settings window. To add one: write its file, name it
//! here and put it in `ALL`.

mod about;
mod general;
mod models;
mod online;
mod pill;
mod words;

use iced::Element;

use super::Message;
use super::key_form::KeyForm;
use super::library::Library;
use super::look::Look;
use super::model_list::ModelList;
use super::pill_form::PillForm;
use super::word_list::WordList;
use crate::helper::remote::Seen;
use crate::settings::Settings;

pub struct Page {
    /// Shown in the sidebar and as the title.
    pub name: &'static str,
    /// Builds what is under the title.
    pub view: fn(&Context) -> Element<'static, Message>,
    /// What Enter does on each control that Tab stops at, in that order.
    pub controls: fn(&Context) -> Vec<Message>,
    /// What the left or the right arrow key does on the control with this
    /// place in `controls`. `true` is the right one.
    pub arrows: fn(&Context, usize, bool) -> Option<Message>,
    /// The ids of the page's text fields. Tab visits them one after the
    /// other.
    pub fields: &'static [&'static str],
    /// How many controls Tab visits before the first text field.
    pub before_fields: usize,
}

/// What a page is drawn from.
pub struct Context<'a> {
    pub settings: &'a Settings,
    pub library: &'a Library,
    /// The search box of the Models page.
    pub list: &'a ModelList,
    pub words: &'a WordList,
    pub pill: &'a PillForm,
    pub key: &'a KeyForm,
    /// What is known about the helper that waits for the shortcut. Nothing
    /// until it has been looked at.
    pub helper: Option<&'a Seen>,
    pub look: Look,
    /// Which of the page's controls the keyboard is on.
    pub focus: Option<usize>,
}

/// The name of the page with the models.
pub const MODELS: &str = "Models";

/// For a page on which the arrow keys do nothing.
pub fn no_arrows(_context: &Context, _control: usize, _right: bool) -> Option<Message> {
    None
}

/// In the order of the sidebar.
pub const ALL: &[Page] = &[
    general::PAGE,
    models::PAGE,
    words::PAGE,
    pill::PAGE,
    online::PAGE,
    about::PAGE,
];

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
        assert_eq!(find("my words"), Some(2));
        assert_eq!(find("pill"), Some(3));
        assert_eq!(find("online"), Some(4));
        assert_eq!(find("about"), Some(ALL.len() - 1));
        assert_eq!(find(""), None);
        assert_eq!(find("model"), None);
    }
}
