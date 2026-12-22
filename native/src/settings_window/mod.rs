//! The Settings window: a normal desktop window with a list of pages on the
//! left and the chosen page on the right. Every change is saved at once.

mod library;
mod look;
mod pages;
mod switch;
mod widgets;

use std::sync::Mutex;

use iced::futures::channel::mpsc::unbounded;
use iced::keyboard::{self, Key, key::Named};
use iced::widget::{Space, button, column, container, row, scrollable, text};
use iced::window::{self, settings::PlatformSpecific};
use iced::{Element, Length, Size, Task, Theme, theme};

use crate::download;
use crate::linux::instance::{self, Claim};
use crate::linux::{self, APP_ID, color_scheme};
use crate::settings::Settings;
use library::{Action, Library};
use look::Look;
use pages::{Context, Page};

const SIZE: Size = Size::new(760.0, 520.0);
const MIN_SIZE: Size = Size::new(560.0, 380.0);
const SIDEBAR_WIDTH: f32 = 196.0;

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
    Key(keyboard::Event),
    /// The Settings were started again, maybe with the name of a page.
    Launched(String),
    /// The desktop went dark or light.
    Dark(bool),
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
        let state = State {
            settings: Settings::load(),
            library: Library::new(linux::models_dir(), downloads.clone()),
            page: first_page,
            focus: None,
            look: Look::new(color_scheme::is_dark(), font),
            problem: None,
        };
        let messages = messages.lock().unwrap().take();
        (state, messages.map_or_else(Task::none, Task::stream))
    };

    iced::application(boot, State::update, State::view)
        .title("MicFloat Settings")
        .theme(|state: &State| state.look.theme())
        .style(|state, _| theme::Style {
            background_color: state.look.window,
            text_color: state.look.ink,
        })
        .subscription(|_| keyboard::listen().map(Message::Key))
        .window(window::Settings {
            size: SIZE,
            min_size: Some(MIN_SIZE),
            platform_specific: PlatformSpecific {
                application_id: APP_ID.into(),
                ..PlatformSpecific::default()
            },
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

struct State {
    settings: Settings,
    library: Library,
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
                if self.library.hear(index, run, event, &mut self.settings) {
                    self.save();
                }
            }
            Message::Key(keyboard::Event::KeyPressed { key, modifiers, .. }) => match key {
                Key::Named(Named::Tab) => self.move_focus(!modifiers.shift()),
                Key::Named(Named::Enter | Named::Space) => self.press_focused(),
                Key::Named(Named::Escape) => self.focus = None,
                _ => {}
            },
            Message::Key(_) => {}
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
            Message::Dark(dark) => self.look = Look::new(dark, self.look.font),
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

    fn context(&self) -> Context<'_> {
        Context {
            settings: &self.settings,
            library: &self.library,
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

    fn press_focused(&mut self) {
        let Some(focus) = self.focus else { return };
        match focus.checked_sub(pages::ALL.len()) {
            None => self.page = focus,
            Some(control) => {
                let mut controls = (self.page().controls)(&self.context());
                if control < controls.len() {
                    // None of them starts a task.
                    let _ = self.update(controls.swap_remove(control));
                    // A click takes the focus away, a key keeps it.
                    self.focus = Some(focus);
                }
            }
        }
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
            widgets::mark(look),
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
                .width(Length::Fill)
                .height(Length::Fill)
                .style(move |theme: &Theme, status| look.scrollbar(theme, status)),
        ]
        .into()
    }
}
