//! Colours, sizes and fonts of the Settings window. The colours are the
//! pill's, with a few more steps between them.
//!
//! No shadows and no see-through colours: the software renderer redraws only
//! what changed, and a shadow is then painted again over what did not.

use iced::font::{Family, Weight};
use iced::theme::Palette;
use iced::overlay::menu;
use iced::widget::{button, container, pick_list, progress_bar, scrollable, slider, text_input};
use iced::{Border, Color, Font, Shadow, Theme, border};

use super::widgets::Role;

pub const TITLE: f32 = 24.0;
pub const TEXT: f32 = 14.0;
pub const SMALL: f32 = 12.5;
const CARD_RADIUS: f32 = 14.0;
pub const ROW_RADIUS: f32 = 9.0;
const BUTTON_RADIUS: f32 = 8.0;

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Look {
    /// Whether the desktop is dark.
    pub dark: bool,
    pub font: Font,
    /// Behind the open page.
    pub window: Color,
    pub sidebar: Color,
    pub card: Color,
    /// Thin lines: around cards and between rows.
    pub line: Color,
    pub ink: Color,
    /// Helper text.
    pub muted: Color,
    /// Text that matters least, such as the version.
    pub faint: Color,
    /// Under the pointer, in the sidebar and in a card.
    pub name_hover: Color,
    pub row_hover: Color,
    /// Behind the name of the open page.
    pub chosen: Color,
    /// Around what the keyboard is on.
    pub focus: Color,
    pub error: Color,
    /// A main button under the pointer. At rest it has the colour of ink.
    pub main_hover: Color,
    /// Behind a small label such as "In use".
    pub badge: Color,
    /// Behind selected text in a text field.
    pub selection: Color,
    /// A piece of desktop behind the preview of the pill: a middle tone, on
    /// which light and dark pills both stand out.
    pub desktop: Color,
    /// The lines of a page on that desktop, which show through a pill that
    /// is transparent.
    pub desktop_lines: Color,
    pub switch_on: Color,
    pub switch_off: Color,
    pub knob_on: Color,
    pub knob_off: Color,
}

/// The font for all text: the given family, or else the system's sans serif.
pub fn font(family: Option<String>) -> Font {
    // The name has to live as long as the program, and is made only once.
    family.map_or(Font::DEFAULT, |family| Font {
        family: Family::Name(family.leak()),
        ..Font::DEFAULT
    })
}

impl Look {
    pub fn new(dark: bool, font: Font) -> Self {
        if dark {
            Self {
                dark,
                font,
                window: Color::from_rgb8(0x1f, 0x1d, 0x1b),
                sidebar: Color::from_rgb8(0x19, 0x18, 0x16),
                card: Color::from_rgb8(0x29, 0x26, 0x24),
                line: Color::from_rgb8(0x38, 0x34, 0x30),
                ink: Color::from_rgb8(0xf4, 0xee, 0xdf),
                muted: Color::from_rgb8(0xa8, 0xa0, 0x92),
                faint: Color::from_rgb8(0x7d, 0x76, 0x6b),
                name_hover: Color::from_rgb8(0x24, 0x23, 0x20),
                row_hover: Color::from_rgb8(0x32, 0x2f, 0x2c),
                chosen: Color::from_rgb8(0x2f, 0x2d, 0x2a),
                focus: Color::from_rgb8(0xe3, 0xa8, 0x62),
                error: Color::from_rgb8(0xff, 0x7b, 0x72),
                main_hover: Color::from_rgb8(0xd9, 0xd2, 0xc2),
                badge: Color::from_rgb8(0x45, 0x40, 0x3a),
                selection: Color::from_rgb8(0x5e, 0x4b, 0x33),
                desktop: Color::from_rgb8(0x4d, 0x49, 0x43),
                desktop_lines: Color::from_rgb8(0x62, 0x5d, 0x56),
                switch_on: Color::from_rgb8(0xf4, 0xee, 0xdf),
                switch_off: Color::from_rgb8(0x4a, 0x45, 0x3f),
                knob_on: Color::from_rgb8(0x24, 0x22, 0x20),
                knob_off: Color::from_rgb8(0xc4, 0xbc, 0xad),
            }
        } else {
            Self {
                dark,
                font,
                window: Color::from_rgb8(0xfb, 0xf5, 0xe6),
                sidebar: Color::from_rgb8(0xf4, 0xec, 0xd9),
                card: Color::from_rgb8(0xff, 0xfc, 0xf4),
                line: Color::from_rgb8(0xe8, 0xde, 0xc7),
                ink: Color::from_rgb8(0x2b, 0x27, 0x22),
                muted: Color::from_rgb8(0x70, 0x68, 0x5c),
                faint: Color::from_rgb8(0x9a, 0x91, 0x82),
                name_hover: Color::from_rgb8(0xea, 0xe2, 0xd0),
                row_hover: Color::from_rgb8(0xf6, 0xf1, 0xe6),
                chosen: Color::from_rgb8(0xe0, 0xd8, 0xc7),
                focus: Color::from_rgb8(0xb8, 0x74, 0x2e),
                error: Color::from_rgb8(0xc0, 0x2b, 0x2b),
                main_hover: Color::from_rgb8(0x4a, 0x44, 0x3c),
                badge: Color::from_rgb8(0xe0, 0xd8, 0xc7),
                selection: Color::from_rgb8(0xf0, 0xd9, 0xb5),
                desktop: Color::from_rgb8(0xcd, 0xc5, 0xb5),
                desktop_lines: Color::from_rgb8(0xb7, 0xae, 0x9c),
                switch_on: Color::from_rgb8(0x2b, 0x27, 0x22),
                switch_off: Color::from_rgb8(0xcf, 0xc3, 0xa9),
                knob_on: Color::from_rgb8(0xff, 0xfd, 0xf7),
                knob_off: Color::from_rgb8(0xff, 0xfd, 0xf7),
            }
        }
    }

    pub fn medium(&self) -> Font {
        Font {
            weight: Weight::Medium,
            ..self.font
        }
    }

    pub fn semibold(&self) -> Font {
        Font {
            weight: Weight::Semibold,
            ..self.font
        }
    }

    /// For the few widgets that are not styled here.
    pub fn theme(&self) -> Theme {
        Theme::custom(
            "MicFloat",
            Palette {
                background: self.window,
                text: self.ink,
                primary: self.ink,
                success: self.ink,
                warning: self.focus,
                danger: self.error,
            },
        )
    }

    pub fn card(&self) -> container::Style {
        container::Style {
            background: Some(self.card.into()),
            border: Border {
                color: self.line,
                width: 1.0,
                radius: CARD_RADIUS.into(),
            },
            snap: true,
            ..container::Style::default()
        }
    }

    /// For a box one pixel wide or high. On whole pixels, so that every line
    /// looks the same.
    pub fn thin_line(&self) -> container::Style {
        container::Style {
            background: Some(self.line.into()),
            snap: true,
            ..container::Style::default()
        }
    }

    /// A row of a card that can be clicked.
    pub fn row(&self, status: button::Status) -> button::Style {
        let background = match status {
            button::Status::Hovered | button::Status::Pressed => Some(self.row_hover.into()),
            _ => None,
        };
        button::Style {
            background,
            text_color: self.ink,
            border: border::rounded(ROW_RADIUS),
            ..button::Style::default()
        }
    }

    pub fn page_name(&self, open: bool, focused: bool, status: button::Status) -> button::Style {
        let hovered = matches!(status, button::Status::Hovered | button::Status::Pressed);
        let background = if open {
            Some(self.chosen.into())
        } else if hovered {
            Some(self.name_hover.into())
        } else {
            None
        };
        button::Style {
            background,
            text_color: if open || hovered { self.ink } else { self.muted },
            border: Border {
                color: if focused { self.focus } else { Color::TRANSPARENT },
                width: 2.0,
                radius: ROW_RADIUS.into(),
            },
            ..button::Style::default()
        }
    }

    /// A button with a word on it.
    pub fn action(&self, role: Role, focused: bool, status: button::Status) -> button::Style {
        let hovered = matches!(status, button::Status::Hovered | button::Status::Pressed);
        let (background, text_color, edge) = match (role, hovered) {
            (Role::Main, false) => (self.ink, self.card, self.ink),
            (Role::Main, true) => (self.main_hover, self.card, self.main_hover),
            (Role::Plain, false) => (self.card, self.ink, self.line),
            (Role::Plain, true) => (self.row_hover, self.ink, self.line),
            (Role::Danger, false) => (self.card, self.error, self.line),
            (Role::Danger, true) => (self.row_hover, self.error, self.line),
        };
        button::Style {
            background: Some(background.into()),
            text_color,
            border: Border {
                color: if focused { self.focus } else { edge },
                width: if focused { 2.0 } else { 1.0 },
                radius: BUTTON_RADIUS.into(),
            },
            snap: true,
            ..button::Style::default()
        }
    }

    /// A quiet word that can be clicked.
    pub fn link(&self, focused: bool, status: button::Status) -> button::Style {
        let hovered = matches!(status, button::Status::Hovered | button::Status::Pressed);
        button::Style {
            background: hovered.then(|| self.row_hover.into()),
            text_color: if hovered { self.ink } else { self.muted },
            border: Border {
                color: if focused { self.focus } else { self.line },
                width: if focused { 2.0 } else { 1.0 },
                radius: BUTTON_RADIUS.into(),
            },
            snap: true,
            ..button::Style::default()
        }
    }

    /// A small button with only a sign on it.
    pub fn icon(&self, focused: bool, status: button::Status) -> button::Style {
        let hovered = matches!(status, button::Status::Hovered | button::Status::Pressed);
        button::Style {
            background: hovered.then(|| self.row_hover.into()),
            border: Border {
                color: if focused { self.focus } else { Color::TRANSPARENT },
                width: 2.0,
                radius: 99.0.into(),
            },
            ..button::Style::default()
        }
    }

    /// A text field, set a little into its card.
    pub fn field(&self, status: text_input::Status) -> text_input::Style {
        let (color, width) = match status {
            text_input::Status::Focused { .. } => (self.focus, 2.0),
            text_input::Status::Hovered => (self.faint, 1.0),
            text_input::Status::Active | text_input::Status::Disabled => (self.switch_off, 1.0),
        };
        text_input::Style {
            background: self.window.into(),
            border: Border {
                color,
                width,
                radius: BUTTON_RADIUS.into(),
            },
            icon: self.muted,
            placeholder: self.faint,
            value: self.ink,
            selection: self.selection,
        }
    }

    /// A box that opens a list to choose one of many things from.
    pub fn picker(&self, focused: bool, status: pick_list::Status) -> pick_list::Style {
        let hovered = status != pick_list::Status::Active;
        pick_list::Style {
            text_color: self.ink,
            placeholder_color: self.faint,
            handle_color: self.muted,
            background: if hovered { self.row_hover } else { self.window }.into(),
            border: Border {
                color: if focused { self.focus } else { self.switch_off },
                width: if focused { 2.0 } else { 1.0 },
                radius: BUTTON_RADIUS.into(),
            },
        }
    }

    /// The list that such a box opens.
    pub fn picker_list(&self) -> menu::Style {
        menu::Style {
            background: self.card.into(),
            border: Border {
                color: self.switch_off,
                width: 1.0,
                radius: BUTTON_RADIUS.into(),
            },
            text_color: self.ink,
            selected_text_color: self.ink,
            selected_background: self.badge.into(),
            shadow: Shadow::default(),
        }
    }

    /// The ring of one of a few choices.
    pub fn radio(&self, chosen: bool, focused: bool) -> container::Style {
        let (color, width) = match (focused, chosen) {
            (true, _) => (self.focus, 2.0),
            (false, true) => (self.ink, 1.5),
            (false, false) => (self.faint, 1.5),
        };
        container::Style {
            background: Some(self.card.into()),
            border: Border {
                color,
                width,
                radius: 99.0.into(),
            },
            ..container::Style::default()
        }
    }

    /// The dot in the ring of the choice that is chosen.
    pub fn radio_dot(&self, chosen: bool) -> container::Style {
        container::Style {
            background: chosen.then(|| self.ink.into()),
            border: border::rounded(99),
            ..container::Style::default()
        }
    }

    /// A colour sample with its name under it.
    pub fn sample(&self, chosen: bool, status: button::Status) -> button::Style {
        let hovered = matches!(status, button::Status::Hovered | button::Status::Pressed);
        button::Style {
            text_color: if chosen || hovered { self.ink } else { self.muted },
            ..button::Style::default()
        }
    }

    /// One of the user's own colours, with its name. Pressed, it opens the
    /// picker for that colour.
    pub fn well(&self, open: bool, focused: bool, status: button::Status) -> button::Style {
        let hovered = matches!(status, button::Status::Hovered | button::Status::Pressed);
        let background = if open {
            self.badge
        } else if hovered {
            self.row_hover
        } else {
            self.window
        };
        button::Style {
            background: Some(background.into()),
            text_color: self.ink,
            border: Border {
                color: if focused { self.focus } else { self.line },
                width: if focused { 2.0 } else { 1.0 },
                radius: BUTTON_RADIUS.into(),
            },
            snap: true,
            ..button::Style::default()
        }
    }

    /// A small round sample of a colour.
    pub fn chip(&self, colour: Color) -> container::Style {
        container::Style {
            background: Some(colour.into()),
            border: Border {
                color: self.switch_off,
                width: 1.0,
                radius: 99.0.into(),
            },
            ..container::Style::default()
        }
    }

    /// The small pill in one of the places on the drawing of the screen.
    pub fn place_mark(&self, chosen: bool) -> container::Style {
        container::Style {
            background: Some(if chosen { self.ink } else { self.switch_off }.into()),
            border: border::rounded(99),
            ..container::Style::default()
        }
    }

    /// A bar with a knob that is dragged along it.
    pub fn slider(&self, status: slider::Status) -> slider::Style {
        let knob = match status {
            slider::Status::Active => self.ink,
            slider::Status::Hovered | slider::Status::Dragged => self.main_hover,
        };
        slider::Style {
            rail: slider::Rail {
                backgrounds: (self.ink.into(), self.switch_off.into()),
                width: 4.0,
                border: border::rounded(2),
            },
            handle: slider::Handle {
                shape: slider::HandleShape::Circle { radius: 8.0 },
                background: knob.into(),
                border_width: 2.0,
                border_color: self.card,
            },
        }
    }

    /// The keyboard's ring around something that has no ring of its own.
    pub fn ring(&self, focused: bool) -> container::Style {
        container::Style {
            border: Border {
                color: if focused { self.focus } else { Color::TRANSPARENT },
                width: 2.0,
                radius: 99.0.into(),
            },
            ..container::Style::default()
        }
    }

    /// The box around a few choices that sit side by side.
    pub fn segments(&self) -> container::Style {
        container::Style {
            background: Some(self.window.into()),
            border: Border {
                color: self.line,
                width: 1.0,
                radius: (BUTTON_RADIUS + 2.0).into(),
            },
            snap: true,
            ..container::Style::default()
        }
    }

    /// One of the choices in such a box.
    pub fn segment(&self, chosen: bool, focused: bool, status: button::Status) -> button::Style {
        let hovered = matches!(status, button::Status::Hovered | button::Status::Pressed);
        let background = if chosen {
            Some(self.badge.into())
        } else if hovered {
            Some(self.row_hover.into())
        } else {
            None
        };
        button::Style {
            background,
            text_color: if chosen || hovered { self.ink } else { self.muted },
            border: Border {
                color: if focused { self.focus } else { Color::TRANSPARENT },
                width: 2.0,
                radius: (BUTTON_RADIUS - 1.0).into(),
            },
            snap: true,
            ..button::Style::default()
        }
    }

    /// A key of the keyboard, with its name on it.
    pub fn key_cap(&self) -> container::Style {
        container::Style {
            background: Some(self.window.into()),
            text_color: Some(self.ink),
            border: Border {
                color: self.switch_off,
                width: 1.0,
                radius: 6.0.into(),
            },
            snap: true,
            ..container::Style::default()
        }
    }

    pub fn badge(&self) -> container::Style {
        container::Style {
            background: Some(self.badge.into()),
            text_color: Some(self.ink),
            border: border::rounded(99),
            ..container::Style::default()
        }
    }

    pub fn progress(&self) -> progress_bar::Style {
        progress_bar::Style {
            background: self.line.into(),
            bar: self.ink.into(),
            border: border::rounded(3),
        }
    }

    /// A thin bar that is only there while the page is too long.
    pub fn scrollbar(&self, theme: &Theme, status: scrollable::Status) -> scrollable::Style {
        let mut style = scrollable::default(theme, status);
        let active = matches!(
            status,
            scrollable::Status::Hovered { .. } | scrollable::Status::Dragged { .. }
        );
        for rail in [&mut style.vertical_rail, &mut style.horizontal_rail] {
            rail.background = None;
            rail.border = Border::default();
            rail.scroller.background = if active { self.faint } else { self.line }.into();
            rail.scroller.border = border::rounded(4);
        }
        style.container = container::Style::default();
        style
    }
}
