//! The Settings window: a normal desktop window with a list of pages on the
//! left and the chosen page on the right. Every change is saved at once.

mod color_picker;
mod key_form;
mod library;
mod logo;
mod look;
mod model_list;
mod pages;
mod pill_form;
mod pill_preview;
mod switch;
mod widgets;
mod word_list;

use std::sync::Mutex;

use iced::futures::channel::mpsc::unbounded;
use iced::keyboard::{self, Key, key::Named};
use iced::widget::{Space, button, column, container, operation, row, scrollable, text};
use iced::window;
use iced::{Element, Event, Length, Size, Subscription, Task, Theme, event, mouse, theme};

use crate::download;
use crate::helper::remote::{self, Seen, Watch};
use crate::platform::instance::{self, Claim};
use crate::platform::key_file::KeyFile;
use crate::platform::{self, APP_ID, color_scheme};
use crate::settings::{Settings, ShortcutMode};
use key_form::KeyForm;
use library::{Action, Library};
use look::Look;
use model_list::ModelList;
use pages::{Context, Page};
use pill_form::PillForm;
use word_list::WordList;

/// High enough for the Pill page, the longest one, on a small laptop screen.
const SIZE: Size = Size::new(760.0, 680.0);
const MIN_SIZE: Size = Size::new(560.0, 380.0);
const SIDEBAR_WIDTH: f32 = 196.0;
/// No text field has this id, so focusing it takes the keyboard from all.
const NO_FIELD: &str = "no field";
/// The part of the window that scrolls when a page is too long for it.
const PAGE: &str = "page";

/// How far down a page its control is, from 0 at the top to 1 at the
/// bottom, going by its place among the controls. The page scrolls this
/// far, so that the control the keyboard reaches can be seen.
fn way_down(control: usize, controls: usize) -> f32 {
    match controls {
        0 | 1 => 0.0,
        _ => control.min(controls - 1) as f32 / (controls - 1) as f32,
    }
}

/// Where the keyboard is after Enter on a button of a model, as a place
/// among the controls of the page: where it was, if that is still a control
/// of this model. The press may have taken the button away, or moved the
/// model to another part of the page: then the keyboard is on the first
/// control of the model, and not on a button of another one.
fn stays_with_model(place: usize, model: usize, controls: &[Message]) -> usize {
    let of_model = |message: &Message| matches!(message, Message::Model(index, _) if *index == model);
    if controls.get(place).is_some_and(of_model) {
        return place;
    }
    let first = controls.iter().position(of_model);
    first.unwrap_or(place.min(controls.len().saturating_sub(1)))
}

#[derive(Debug, Clone)]
pub enum Message {
    /// A click on a page name.
    Open(usize),
    /// A click on a control.
    Change(fn(&mut Settings)),
    /// A click on a button of a model, by its place in the catalogue.
    Model(usize, Action),
    /// News from a download: the model, which of its downloads, and what.
    Download(usize, u32, download::Event),
    /// Something typed in the search box of the Models page, or a language
    /// chosen there.
    Models(model_list::Action),
    /// Something chosen, picked or typed on the Pill page.
    Pill(pill_form::Action),
    /// Something typed or pressed on the My words page.
    Words(word_list::Action),
    /// Something typed or pressed on the Online page, or an answer of the
    /// service.
    Online(key_form::Action),
    /// A click in the shortcut's part of the General page, or news of the
    /// helper.
    Shortcut(ShortcutAction),
    Key(keyboard::Event),
    /// Tab or Shift+Tab was pressed, and the keyboard was in this text field
    /// of the page.
    Tab(bool, Option<usize>),
    /// A mouse button went down somewhere in the window.
    Click,
    /// The text field of the page that the keyboard is in, asked after a
    /// click, or none after Escape in a field.
    Field(Option<usize>),
    /// The Settings were started again, maybe with the name of a page.
    Launched(String),
    /// The desktop went dark or light.
    Dark(bool),
}

#[derive(Debug, Clone)]
pub enum ShortcutAction {
    /// Switch the helper on or off.
    Toggle,
    Mode(ShortcutMode),
    /// The button next to the key: change the key, or start a helper that
    /// does not run.
    Key,
    /// What the helper is doing has changed.
    Seen(Seen),
}

/// Shows the window until the user closes it, first on the named page if
/// there is a name. If the window is open already, tells that one to show
/// itself, and that page, instead. Must run on the main thread.
pub fn run(page: Option<&str>) -> Result<i32, String> {
    let first_page = match page {
        Some(name) => pages::find(name).ok_or(format!("the Settings have no page {name}"))?,
        None => 0,
    };
    let instance = match instance::claim_settings(page.unwrap_or_default()) {
        Ok(Claim::First(instance)) => instance,
        Ok(Claim::Told) => return Ok(0),
        Err(error) => return Err(format!("could not check for an open window: {error}")),
    };
    let (sender, messages) = unbounded();
    let launched = sender.clone();
    let downloads = sender.clone();
    let answers = sender.clone();
    let helper = sender.clone();
    instance
        .on_launch(move |page| {
            let _ = launched.unbounded_send(Message::Launched(page));
        })
        .map_err(|error| format!("could not listen for a second launch: {error}"))?;
    color_scheme::watch(move |dark| {
        let _ = sender.unbounded_send(Message::Dark(dark));
    });

    let font = look::font(color_scheme::ui_font());
    let messages = Mutex::new(Some(messages));
    let boot = move || {
        let settings = Settings::load();
        // The shortcut is on until the user turns it off, so opening the
        // Settings is also what makes it work the first time.
        let helper = helper.clone();
        let helper_watch = remote::watch(settings.shortcut.enabled, move |seen| {
            let _ = helper.unbounded_send(Message::Shortcut(ShortcutAction::Seen(seen)));
        });
        let state = State {
            settings,
            library: Library::new(platform::models_dir(), downloads.clone()),
            list: ModelList::default(),
            words: WordList::default(),
            pill: PillForm::default(),
            key: KeyForm::new(KeyFile::of_user(), answers.clone()),
            helper: None,
            helper_watch,
            page: first_page,
            focus: None,
            look: Look::new(color_scheme::is_dark(), font),
            problem: None,
        };
        let messages = messages.lock().unwrap().take();
        let messages = messages.map_or_else(Task::none, Task::stream);
        // The window is open when these run.
        let dress = with_window(platform::dress_window);
        let title_bar = colour_title_bar(color_scheme::is_dark());
        (state, Task::batch([dress, title_bar, messages]))
    };

    iced::application(boot, State::update, State::view)
        .title("MicFloat Settings")
        .theme(|state: &State| state.look.theme())
        .style(|state, _| theme::Style {
            background_color: state.look.window,
            text_color: state.look.ink,
        })
        .subscription(|_| {
            Subscription::batch([
                keyboard::listen().map(Message::Key),
                event::listen_with(|event, status, _| match event {
                    Event::Mouse(mouse::Event::ButtonPressed(_)) => Some(Message::Click),
                    // Only a text field takes Escape for itself, and it
                    // lets go of the keyboard with it.
                    Event::Keyboard(keyboard::Event::KeyPressed {
                        key: Key::Named(Named::Escape),
                        ..
                    }) if status == event::Status::Captured => Some(Message::Field(None)),
                    _ => None,
                }),
            ])
        })
        .window(window::Settings {
            size: SIZE,
            min_size: Some(MIN_SIZE),
            platform_specific: platform::app_window(),
            ..window::Settings::default()
        })
        .settings(iced::Settings {
            id: Some(APP_ID.into()),
            default_font: font,
            default_text_size: look::TEXT.into(),
            antialiasing: true,
            ..iced::Settings::default()
        })
        .run()
        .map_err(|error| error.to_string())?;
    Ok(0)
}

/// Does something with the open window, which the system knows by a number.
fn with_window(act: impl Fn(u64) + Send + 'static) -> Task<Message> {
    window::latest()
        .and_then(window::raw_id::<u64>)
        .then(move |window| {
            act(window);
            Task::none()
        })
}

fn colour_title_bar(dark: bool) -> Task<Message> {
    with_window(move |window| platform::colour_title_bar(window, dark))
}

/// Which of these text fields the keyboard is in, by its place in the list.
fn focused_field(fields: &'static [&'static str]) -> Task<Option<usize>> {
    fields
        .iter()
        .enumerate()
        .fold(Task::done(None), |found, (index, id)| {
            found.then(move |found: Option<usize>| {
                // A field that is not on the page now gives no answer, and
                // collecting turns that into an answer: not in this one.
                operation::is_focused(*id)
                    .collect()
                    .map(move |is| found.or(is.contains(&true).then_some(index)))
            })
        })
}

struct State {
    settings: Settings,
    library: Library,
    list: ModelList,
    words: WordList,
    pill: PillForm,
    key: KeyForm,
    /// What was last seen of the shortcut's helper. Nothing until it has
    /// been looked at, and again after it was switched.
    helper: Option<Seen>,
    helper_watch: Watch,
    /// An index into `pages::ALL`.
    page: usize,
    /// What the keyboard is on: first the page names, then the controls of the
    /// open page. Nothing until Tab is pressed, and nothing after a click.
    focus: Option<usize>,
    look: Look,
    /// Why the last change could not be saved.
    problem: Option<String>,
}

impl State {
    fn page(&self) -> &'static Page {
        &pages::ALL[self.page]
    }

    fn update(&mut self, message: Message) -> Task<Message> {
        match message {
            Message::Open(page) => {
                self.page = page;
                self.focus = None;
            }
            Message::Change(change) => {
                self.focus = None;
                self.change(change);
            }
            Message::Model(index, action) => {
                self.focus = None;
                if self.library.act(index, action, &mut self.settings) {
                    self.save();
                }
            }
            Message::Download(index, run, event) => {
                let listed = self.list.listing(&self.library);
                if self.library.hear(index, run, event, &mut self.settings) {
                    self.save();
                }
                // A download that ends moves its model up the page, and the
                // keyboard's ring would be on another button than before.
                if self.page().name == pages::MODELS && self.list.listing(&self.library) != listed {
                    self.focus = None;
                }
            }
            Message::Models(action) => {
                self.focus = None;
                let outcome = self.list.act(action, &mut self.settings);
                return self.follow(outcome);
            }
            Message::Pill(action) => {
                self.focus = None;
                let outcome = self.pill.act(action, &mut self.settings.pill);
                return self.follow(outcome);
            }
            Message::Words(action) => {
                self.focus = None;
                let outcome = self.words.act(action, &mut self.settings);
                return self.follow(outcome);
            }
            // An answer of the service is no click: the focus stays.
            Message::Online(action @ key_form::Action::Checked(..)) => {
                self.key.act(action, &mut self.settings);
            }
            Message::Online(action) => {
                self.focus = None;
                let outcome = self.key.act(action, &mut self.settings);
                return self.follow(outcome);
            }
            // News of the helper is no click: the focus stays.
            Message::Shortcut(ShortcutAction::Seen(seen)) => self.helper = Some(seen),
            Message::Shortcut(action) => {
                self.focus = None;
                self.shortcut(action);
            }
            Message::Key(keyboard::Event::KeyPressed { key, modifiers, .. }) => match key {
                Key::Named(Named::Tab) => {
                    let forward = !modifiers.shift();
                    // A click may have put the keyboard in a text field.
                    return focused_field(self.page().fields)
                        .map(move |field| Message::Tab(forward, field));
                }
                Key::Named(Named::Enter | Named::Space) => return self.press_focused(),
                Key::Named(Named::ArrowLeft) => return self.arrow_on_focused(false),
                Key::Named(Named::ArrowRight) => return self.arrow_on_focused(true),
                Key::Named(Named::Escape) => self.focus = None,
                _ => {}
            },
            Message::Key(_) => {}
            Message::Tab(forward, field) => {
                if let Some(field) = field {
                    self.focus = Some(pages::ALL.len() + self.page().before_fields + field);
                }
                self.move_focus(forward);
                if field.is_some() {
                    self.left_field();
                }
                return Task::batch([self.focus_field(), self.show_focused()]);
            }
            // The ring is for the keyboard. A text field shows its own.
            Message::Click => {
                self.focus = None;
                // The click may have taken the keyboard out of a field.
                return focused_field(self.page().fields).map(Message::Field);
            }
            Message::Field(Some(_)) => {}
            Message::Field(None) => {
                self.focus = None;
                self.left_field();
            }
            Message::Launched(page) => {
                if let Some(page) = pages::find(&page) {
                    self.page = page;
                    self.focus = None;
                }
                // A Wayland window cannot raise itself. This is as far as it
                // may go: the desktop marks it as wanting attention.
                return window::latest().and_then(|id| {
                    Task::batch([
                        window::minimize(id, false),
                        window::gain_focus(id),
                        window::request_user_attention(
                            id,
                            Some(window::UserAttention::Informational),
                        ),
                    ])
                });
            }
            Message::Dark(dark) => {
                self.look = Look::new(dark, self.look.font);
                return colour_title_bar(dark);
            }
        }
        Task::none()
    }

    fn change(&mut self, change: fn(&mut Settings)) {
        change(&mut self.settings);
        self.save();
    }

    fn save(&mut self) {
        self.problem = self.settings.save().err().map(|error| error.to_string());
    }

    fn shortcut(&mut self, action: ShortcutAction) {
        let switched = match action {
            ShortcutAction::Toggle => {
                let shortcut = &mut self.settings.shortcut;
                shortcut.enabled = !shortcut.enabled;
                let on = shortcut.enabled;
                self.save();
                if on {
                    remote::turn_on()
                } else {
                    remote::turn_off()
                }
            }
            ShortcutAction::Mode(mode) => {
                self.settings.shortcut.mode = mode;
                self.save();
                return;
            }
            ShortcutAction::Key if self.helper.as_ref().is_some_and(|helper| helper.running) => {
                remote::configure();
                return;
            }
            ShortcutAction::Key => remote::turn_on(),
            ShortcutAction::Seen(seen) => {
                self.helper = Some(seen);
                return;
            }
        };
        // What was seen is of the helper before the switch.
        self.helper = None;
        self.helper_watch.look_again();
        if let Err(error) = switched {
            self.problem = Some(error.to_string());
        }
    }

    /// The keyboard is in no text field of the page. Only the colour of the
    /// Pill page cares: it is then written the usual way.
    fn left_field(&mut self) {
        let left = pill_form::Action::Left;
        if self.pill.act(left, &mut self.settings.pill).changed {
            self.save();
        }
    }

    /// Does what an action of a page with text fields led to: saves the
    /// settings and moves the keyboard.
    fn follow(&mut self, outcome: word_list::Outcome) -> Task<Message> {
        if outcome.changed {
            self.save();
        }
        let Some(field) = outcome.focus else {
            return Task::none();
        };
        let page = self.page();
        let place = page.fields.iter().position(|id| *id == field);
        self.focus = place.map(|place| pages::ALL.len() + page.before_fields + place);
        operation::focus(field)
    }

    fn context(&self) -> Context<'_> {
        Context {
            settings: &self.settings,
            library: &self.library,
            list: &self.list,
            words: &self.words,
            pill: &self.pill,
            key: &self.key,
            helper: self.helper.as_ref(),
            look: self.look,
            focus: self
                .focus
                .and_then(|focus| focus.checked_sub(pages::ALL.len())),
        }
    }

    fn move_focus(&mut self, forward: bool) {
        let count = pages::ALL.len() + (self.page().controls)(&self.context()).len();
        self.focus = Some(match (self.focus, forward) {
            (None, true) => 0,
            (None, false) => count - 1,
            (Some(focus), true) => (focus + 1) % count,
            (Some(focus), false) => (focus + count - 1) % count,
        });
    }

    /// Gives the keyboard to the text field that the focus is on, or takes it
    /// from all of them.
    fn focus_field(&self) -> Task<Message> {
        let page = self.page();
        let fields = page.fields;
        if fields.is_empty() {
            return Task::none();
        }
        let field = self
            .focus
            .and_then(|focus| focus.checked_sub(pages::ALL.len() + page.before_fields))
            .and_then(|place| fields.get(place));
        operation::focus(field.copied().unwrap_or(NO_FIELD))
    }

    /// Scrolls a long page to the control that the focus is on.
    fn show_focused(&self) -> Task<Message> {
        let Some(control) = self
            .focus
            .and_then(|focus| focus.checked_sub(pages::ALL.len()))
        else {
            return Task::none();
        };
        let controls = (self.page().controls)(&self.context()).len();
        let offset = scrollable::RelativeOffset {
            x: 0.0,
            y: way_down(control, controls),
        };
        operation::snap_to(PAGE, offset)
    }

    fn press_focused(&mut self) -> Task<Message> {
        let Some(focus) = self.focus else {
            return Task::none();
        };
        match focus.checked_sub(pages::ALL.len()) {
            None => self.page = focus,
            Some(control) => {
                let mut controls = (self.page().controls)(&self.context());
                if control < controls.len() {
                    let pressed = controls.swap_remove(control);
                    let model = match pressed {
                        Message::Model(model, _) => Some(model),
                        _ => None,
                    };
                    let task = self.update(pressed);
                    // A click takes the focus away, a key keeps it, unless
                    // the press moved it to a text field. The press may
                    // have taken controls away: then the last one has it.
                    let controls = (self.page().controls)(&self.context());
                    let last = pages::ALL.len() + controls.len().saturating_sub(1);
                    let kept = self.focus.is_none();
                    self.focus = self.focus.or(Some(focus.min(last)));
                    if let Some(model) = model
                        && kept
                    {
                        let place = stays_with_model(control, model, &controls);
                        self.focus = Some(pages::ALL.len() + place);
                    }
                    return task;
                }
            }
        }
        Task::none()
    }

    /// The left or the right arrow key, for the control the keyboard is on.
    fn arrow_on_focused(&mut self, right: bool) -> Task<Message> {
        let control = self
            .focus
            .and_then(|focus| focus.checked_sub(pages::ALL.len()));
        let message =
            control.and_then(|control| (self.page().arrows)(&self.context(), control, right));
        let Some(message) = message else {
            return Task::none();
        };
        let focus = self.focus;
        let task = self.update(message);
        // As with Enter: a key keeps the focus.
        self.focus = focus;
        task
    }

    fn view(&self) -> Element<'_, Message> {
        row![self.sidebar(), self.content()].into()
    }

    fn sidebar(&self) -> Element<'_, Message> {
        let look = self.look;
        let mut names = column![].spacing(2);
        for (index, page) in pages::ALL.iter().enumerate() {
            let open = index == self.page;
            let focused = self.focus == Some(index);
            let name = text(page.name).font(if open { look.medium() } else { look.font });
            names = names.push(
                button(name)
                    .width(Length::Fill)
                    .padding([8, 12])
                    .on_press(Message::Open(index))
                    .style(move |_, status| look.page_name(open, focused, status)),
            );
        }
        let title = row![
            logo::logo(look),
            text("MicFloat").size(15).font(look.semibold())
        ]
        .spacing(10)
        .align_y(iced::Center);
        let version = text(concat!("Version ", env!("CARGO_PKG_VERSION")))
            .size(look::SMALL)
            .color(look.faint);
        container(
            column![
                container(title).padding([0, 12]),
                Space::new().height(22),
                names,
                Space::new().height(Length::Fill),
                container(version).padding([0, 12]),
            ]
            .height(Length::Fill),
        )
        .width(SIDEBAR_WIDTH)
        .height(Length::Fill)
        .padding([28, 12])
        .style(move |_| container::Style {
            background: Some(look.sidebar.into()),
            ..container::Style::default()
        })
        .into()
    }

    fn content(&self) -> Element<'_, Message> {
        let look = self.look;
        let page = self.page();
        let mut content = column![
            text(page.name).size(look::TITLE).font(look.semibold()),
            Space::new().height(20),
            (page.view)(&self.context()),
        ]
        .max_width(600);
        if let Some(problem) = &self.problem {
            let problem = text(format!("Your change could not be saved: {problem}"))
                .size(look::SMALL)
                .color(look.error);
            content = content.push(Space::new().height(14)).push(problem);
        }
        let line = container(Space::new())
            .width(1)
            .height(Length::Fill)
            .style(move |_| look.thin_line());
        row![
            line,
            scrollable(container(content).padding([23, 36]).center_x(Length::Fill))
                .id(PAGE)
                .width(Length::Fill)
                .height(Length::Fill)
                .style(move |theme: &Theme, status| look.scrollbar(theme, status)),
        ]
        .into()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_keyboard_stays_with_the_model_whose_button_was_pressed() {
        let search = || Message::Models(model_list::Action::Focus);
        let of = |model, action| Message::Model(model, action);
        // "Use" of model 2 was pressed, at place 6, and is gone now.
        let controls = [
            search(),
            of(0, Action::OpenSource),
            of(0, Action::Delete),
            of(2, Action::OpenSource),
            of(2, Action::Delete),
            of(1, Action::OpenSource),
            of(1, Action::Download),
        ];
        assert_eq!(stays_with_model(6, 2, &controls), 3);
        // A place that is still a control of the model is kept.
        assert_eq!(stays_with_model(4, 2, &controls), 4);
        assert_eq!(stays_with_model(3, 2, &controls), 3);
        // A model that the search no longer shows: the last control has it.
        assert_eq!(stays_with_model(2, 5, &controls), 2);
        assert_eq!(stays_with_model(9, 5, &controls), 6);
        assert_eq!(stays_with_model(0, 5, &[]), 0);
    }

    #[test]
    fn a_long_page_scrolls_from_its_first_control_to_its_last() {
        assert_eq!(way_down(0, 25), 0.0);
        assert_eq!(way_down(24, 25), 1.0);
        assert_eq!(way_down(12, 25), 0.5);
        // A control that has just left the page counts as the last one.
        assert_eq!(way_down(30, 25), 1.0);
        // Nothing to scroll to on a page with one control or none.
        assert_eq!(way_down(0, 1), 0.0);
        assert_eq!(way_down(0, 0), 0.0);
    }
}
