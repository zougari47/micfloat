//! What is open and typed on the Pill page, and what its controls do.

use super::color_picker::{Hsv, Picked};
use super::word_list::Outcome;
use crate::settings::{Pill, PillAnimation, PillColor, PillPosition, PillSize, Rgb, Transparency};

/// The id of the text field with the colour in letters and digits.
pub const HEX: &str = "pill-colour";
pub const FIELDS: &[&str] = &[HEX];

/// How far one press of an arrow key moves the transparency, in percent.
pub const STEP: u8 = 5;

/// One of the two colours that the user picks.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum OwnColor {
    Background,
    Bars,
}

impl OwnColor {
    pub fn of(self, pill: &Pill) -> Rgb {
        match self {
            Self::Background => pill.custom_background,
            Self::Bars => pill.custom_bars,
        }
    }

    fn set(self, pill: &mut Pill, rgb: Rgb) {
        match self {
            Self::Background => pill.custom_background = rgb,
            Self::Bars => pill.custom_bars = rgb,
        }
    }
}

#[derive(Debug, Clone)]
pub enum Action {
    Color(PillColor),
    Size(PillSize),
    Position(PillPosition),
    Animation(PillAnimation),
    /// Switches the smooth motion on or off.
    Smooth,
    /// The slider is here now, in percent.
    Transparency(u8),
    /// An arrow key on the slider: one step more transparent, or less.
    Step(bool),
    /// Opens the picker for this colour, or closes it if it is open for it.
    Edit(OwnColor),
    /// The mouse in the picker.
    Pick(Picked),
    /// The text of the field changed.
    Typed(String),
    /// Enter in the field.
    Entered,
    /// The keyboard is not in the field: a click somewhere else, Tab or
    /// Escape took it out, or it never was there.
    Left,
    /// Puts the keyboard in the field.
    Focus,
    /// Does nothing, for the place of the slider among the controls.
    Nothing,
    /// Back to the pill of a new installation.
    Reset,
}

#[derive(Debug, PartialEq)]
pub struct PillForm {
    /// The colour that the picker is open for.
    pub editing: Option<OwnColor>,
    /// That colour as the picker shows it. Kept here, because the colour in
    /// the settings forgets its hue when it turns grey or black.
    pub hsv: Hsv,
    /// What the field says, which need not be a whole colour yet.
    pub hex: String,
    /// The mouse is still down in the picker, on a colour that is not saved.
    unsaved: bool,
}

impl Default for PillForm {
    fn default() -> Self {
        Self {
            editing: None,
            hsv: Hsv::of(Rgb(0, 0, 0)),
            hex: String::new(),
            unsaved: false,
        }
    }
}

impl PillForm {
    pub fn act(&mut self, action: Action, pill: &mut Pill) -> Outcome {
        let mut outcome = Outcome::default();
        match action {
            Action::Color(color) => {
                pill.color = color;
                if color != PillColor::Custom {
                    self.editing = None;
                } else if self.editing.is_none() {
                    // The user's own colour opens ready to be changed.
                    self.open(OwnColor::Background, pill);
                }
                outcome.changed = true;
            }
            Action::Size(size) => {
                pill.size = size;
                outcome.changed = true;
            }
            Action::Position(position) => {
                pill.position = position;
                outcome.changed = true;
            }
            Action::Animation(animation) => {
                pill.animation = animation;
                outcome.changed = true;
            }
            Action::Smooth => {
                pill.smooth_animations = !pill.smooth_animations;
                outcome.changed = true;
            }
            Action::Transparency(percent) => {
                pill.transparency = Transparency::new(percent);
                outcome.changed = true;
            }
            Action::Step(more) => {
                let percent = pill.transparency.percent();
                let percent = if more {
                    percent.saturating_add(STEP)
                } else {
                    percent.saturating_sub(STEP)
                };
                pill.transparency = Transparency::new(percent);
                outcome.changed = true;
            }
            Action::Edit(own) if self.editing == Some(own) => self.editing = None,
            Action::Edit(own) => self.open(own, pill),
            Action::Pick(Picked::Colour(hsv)) => {
                if let Some(own) = self.editing {
                    self.hsv = hsv;
                    own.set(pill, hsv.rgb());
                    self.hex = hsv.rgb().hex();
                    // Saved when the button is let go: a file for every
                    // step of the mouse would be many files.
                    self.unsaved = true;
                }
                return outcome;
            }
            Action::Pick(Picked::Done) | Action::Nothing => {}
            Action::Typed(text) => {
                self.hex = only_a_colour(&text);
                // The short form waits for Enter: it is also how every
                // long one begins.
                if let Some(own) = self.editing
                    && self.hex.trim_start_matches('#').len() == 6
                    && let Some(rgb) = Rgb::parse(&self.hex)
                {
                    self.take(own, rgb, pill);
                    outcome.changed = true;
                }
            }
            // Leaving the field ends the typing as Enter does.
            Action::Entered | Action::Left => {
                if let Some(own) = self.editing {
                    if let Some(rgb) = Rgb::parse(&self.hex)
                        && rgb != own.of(pill)
                    {
                        self.take(own, rgb, pill);
                        outcome.changed = true;
                    }
                    // What was typed is now the colour, or was none: the
                    // field shows the colour as it is always written.
                    self.hex = own.of(pill).hex();
                }
            }
            Action::Focus => outcome.focus = self.editing.map(|_| HEX),
            Action::Reset => {
                *pill = Pill::default();
                self.editing = None;
                outcome.changed = true;
            }
        }
        outcome.changed |= std::mem::take(&mut self.unsaved);
        outcome
    }

    fn open(&mut self, own: OwnColor, pill: &Pill) {
        let rgb = own.of(pill);
        self.editing = Some(own);
        self.hsv = Hsv::of(rgb);
        self.hex = rgb.hex();
    }

    /// A colour that was typed. The picker keeps its hue if the colour is
    /// the one it shows already, as a grey would lose it.
    fn take(&mut self, own: OwnColor, rgb: Rgb, pill: &mut Pill) {
        own.set(pill, rgb);
        if self.hsv.rgb() != rgb {
            self.hsv = Hsv::of(rgb);
        }
    }
}

/// What of the typed text can be part of a colour: a # at the start, then up
/// to six of the digits 0 to 9 and the letters a to f.
fn only_a_colour(text: &str) -> String {
    let text = text.trim();
    let (mark, digits) = match text.strip_prefix('#') {
        Some(digits) => ("#", digits),
        None => ("", text),
    };
    let digits = digits.chars().filter(char::is_ascii_hexdigit).take(6);
    mark.chars().chain(digits).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn custom() -> Pill {
        Pill {
            color: PillColor::Custom,
            ..Pill::default()
        }
    }

    /// A form with the picker open for the background.
    fn open() -> (PillForm, Pill) {
        let mut pill = Pill::default();
        let mut form = PillForm::default();
        form.act(Action::Color(PillColor::Custom), &mut pill);
        (form, pill)
    }

    #[test]
    fn a_choice_changes_its_own_setting_and_wants_saving() {
        let mut pill = Pill::default();
        let mut form = PillForm::default();
        let choices = [
            Action::Color(PillColor::Rose),
            Action::Size(PillSize::Large),
            Action::Position(PillPosition::TopRight),
            Action::Animation(PillAnimation::Wave),
            Action::Transparency(35),
        ];
        for choice in choices {
            let outcome = form.act(choice.clone(), &mut pill);
            assert!(outcome.changed && outcome.focus.is_none(), "{choice:?}");
        }
        let chosen = Pill {
            color: PillColor::Rose,
            size: PillSize::Large,
            position: PillPosition::TopRight,
            animation: PillAnimation::Wave,
            transparency: Transparency::new(35),
            ..Pill::default()
        };
        assert_eq!(pill, chosen);
        assert_eq!(form, PillForm::default());
    }

    #[test]
    fn the_switch_turns_the_smooth_motion_off_and_on_again() {
        let mut pill = Pill::default();
        let mut form = PillForm::default();
        assert!(pill.smooth_animations);
        assert!(form.act(Action::Smooth, &mut pill).changed);
        let still = Pill {
            smooth_animations: false,
            ..Pill::default()
        };
        assert_eq!(pill, still);
        assert!(form.act(Action::Smooth, &mut pill).changed);
        assert_eq!(pill, Pill::default());
        // Back to default brings the motion back with the rest.
        form.act(Action::Smooth, &mut pill);
        form.act(Action::Reset, &mut pill);
        assert!(pill.smooth_animations);
    }

    #[test]
    fn the_users_own_colour_opens_ready_to_be_changed() {
        let (mut form, mut pill) = open();
        assert_eq!(pill, custom());
        assert_eq!(form.editing, Some(OwnColor::Background));
        assert_eq!(form.hex, "#f4b860");
        assert_eq!(form.hsv.rgb(), pill.custom_background);

        // The other colour takes the picker over, and closes it again.
        assert!(!form.act(Action::Edit(OwnColor::Bars), &mut pill).changed);
        assert_eq!(form.editing, Some(OwnColor::Bars));
        assert_eq!(form.hex, "#2b2722");
        form.act(Action::Edit(OwnColor::Bars), &mut pill);
        assert_eq!(form.editing, None);
        assert_eq!(pill, custom());

        // A theme closes it too, and the two colours are kept for later.
        form.act(Action::Edit(OwnColor::Bars), &mut pill);
        form.act(Action::Color(PillColor::Ocean), &mut pill);
        assert_eq!(form.editing, None);
        assert_eq!(pill.custom_bars, Pill::default().custom_bars);
    }

    #[test]
    fn a_colour_from_the_picker_shows_at_once_and_is_saved_when_the_mouse_lets_go() {
        let (mut form, mut pill) = open();
        let teal = Hsv::of(Rgb(0x10, 0x80, 0x90));
        let outcome = form.act(Action::Pick(Picked::Colour(teal)), &mut pill);
        assert!(!outcome.changed);
        assert_eq!(pill.custom_background, Rgb(0x10, 0x80, 0x90));
        assert_eq!(form.hex, "#108090");
        let black = Hsv { value: 0.0, ..teal };
        assert!(
            !form
                .act(Action::Pick(Picked::Colour(black)), &mut pill)
                .changed
        );
        assert_eq!(pill.custom_background, Rgb(0, 0, 0));
        // Black keeps the hue it was reached from.
        assert_eq!(form.hsv.hue, teal.hue);
        assert_eq!(pill.custom_bars, Pill::default().custom_bars);

        assert!(form.act(Action::Pick(Picked::Done), &mut pill).changed);
        assert!(!form.act(Action::Pick(Picked::Done), &mut pill).changed);

        // A drag that never ended is saved with what comes next.
        form.act(Action::Pick(Picked::Colour(teal)), &mut pill);
        assert!(form.act(Action::Edit(OwnColor::Bars), &mut pill).changed);
        form.act(Action::Pick(Picked::Colour(teal)), &mut pill);
        assert_eq!(pill.custom_bars, Rgb(0x10, 0x80, 0x90));

        // With the picker closed there is nothing to pick for.
        let (mut form, mut pill) = (PillForm::default(), Pill::default());
        form.act(Action::Pick(Picked::Colour(teal)), &mut pill);
        assert!(!form.act(Action::Pick(Picked::Done), &mut pill).changed);
        assert_eq!(pill, Pill::default());
    }

    #[test]
    fn a_typed_colour_counts_once_it_is_whole() {
        let (mut form, mut pill) = open();
        let before = pill.custom_background;
        for part in ["#", "#1", "#1f", "#1f2", "#1f2a", "#1f2a4"] {
            assert!(
                !form.act(Action::Typed(part.into()), &mut pill).changed,
                "{part}"
            );
            assert_eq!(form.hex, part);
            assert_eq!(pill.custom_background, before);
        }
        assert!(form.act(Action::Typed("#1f2a44".into()), &mut pill).changed);
        assert_eq!(pill.custom_background, Rgb(0x1f, 0x2a, 0x44));
        assert_eq!(form.hsv.rgb(), Rgb(0x1f, 0x2a, 0x44));
        // Without the # and in big letters.
        assert!(form.act(Action::Typed("FFD166".into()), &mut pill).changed);
        assert_eq!(pill.custom_background, Rgb(0xff, 0xd1, 0x66));
        assert_eq!(form.hex, "FFD166");

        // What cannot be in a colour is not taken, nor a seventh digit.
        form.act(Action::Typed(" #12 zz34g5678".into()), &mut pill);
        assert_eq!(form.hex, "#123456");
        assert_eq!(pill.custom_background, Rgb(0x12, 0x34, 0x56));
        form.act(Action::Typed("blue".into()), &mut pill);
        assert_eq!(form.hex, "be");
        assert_eq!(pill.custom_background, Rgb(0x12, 0x34, 0x56));
    }

    #[test]
    fn enter_takes_the_short_form_and_tidies_the_field() {
        let (mut form, mut pill) = open();
        form.act(Action::Typed("#0af".into()), &mut pill);
        assert_eq!(pill.custom_background, Pill::default().custom_background);
        assert!(form.act(Action::Entered, &mut pill).changed);
        assert_eq!(pill.custom_background, Rgb(0x00, 0xaa, 0xff));
        assert_eq!(form.hex, "#00aaff");

        // Half a colour is none: the field shows the colour there is.
        form.act(Action::Typed("#12".into()), &mut pill);
        assert!(!form.act(Action::Entered, &mut pill).changed);
        assert_eq!(form.hex, "#00aaff");
        assert_eq!(pill.custom_background, Rgb(0x00, 0xaa, 0xff));

        // Enter on the colour that is there already saves nothing.
        assert!(!form.act(Action::Entered, &mut pill).changed);

        assert_eq!(form.act(Action::Focus, &mut pill).focus, Some(HEX));
        form.act(Action::Edit(OwnColor::Background), &mut pill);
        assert_eq!(form.act(Action::Focus, &mut pill).focus, None);
    }

    #[test]
    fn leaving_the_field_writes_the_colour_the_usual_way() {
        let (mut form, mut pill) = open();
        // A whole colour counts while it is typed, and the text stays as
        // the user wrote it until the field is left.
        assert!(form.act(Action::Typed("FFD166".into()), &mut pill).changed);
        assert_eq!(form.hex, "FFD166");
        assert!(!form.act(Action::Left, &mut pill).changed);
        assert_eq!(form.hex, "#ffd166");
        assert_eq!(pill.custom_background, Rgb(0xff, 0xd1, 0x66));

        // The short form is taken when the field is left, as with Enter.
        form.act(Action::Typed("135".into()), &mut pill);
        assert_eq!(pill.custom_background, Rgb(0xff, 0xd1, 0x66));
        assert!(form.act(Action::Left, &mut pill).changed);
        assert_eq!(form.hex, "#113355");
        assert_eq!(pill.custom_background, Rgb(0x11, 0x33, 0x55));

        // Half a colour is dropped, and leaving again changes nothing.
        form.act(Action::Typed("#1f2a".into()), &mut pill);
        for _ in 0..2 {
            assert!(!form.act(Action::Left, &mut pill).changed);
            assert_eq!(form.hex, "#113355");
            assert_eq!(pill.custom_background, Rgb(0x11, 0x33, 0x55));
        }

        // With the picker closed there is no field to leave.
        let (mut form, mut pill) = (PillForm::default(), Pill::default());
        assert!(!form.act(Action::Left, &mut pill).changed);
        assert_eq!((form, pill), (PillForm::default(), Pill::default()));
    }

    #[test]
    fn the_arrow_keys_move_the_transparency_between_its_ends() {
        let mut pill = Pill::default();
        let mut form = PillForm::default();
        assert!(form.act(Action::Step(false), &mut pill).changed);
        assert_eq!(pill.transparency.percent(), 0);
        for step in 1..=20u8 {
            form.act(Action::Step(true), &mut pill);
            let percent = (step * STEP).min(Transparency::MAX);
            assert_eq!(pill.transparency.percent(), percent);
        }
        form.act(Action::Step(false), &mut pill);
        assert_eq!(pill.transparency.percent(), Transparency::MAX - STEP);
        // The slider cannot go past the end either.
        form.act(Action::Transparency(255), &mut pill);
        assert_eq!(pill.transparency.percent(), Transparency::MAX);
        assert!(!form.act(Action::Nothing, &mut pill).changed);
    }

    #[test]
    fn reset_gives_the_pill_of_a_new_installation() {
        let (mut form, mut pill) = open();
        form.act(Action::Typed("#123456".into()), &mut pill);
        form.act(Action::Size(PillSize::Small), &mut pill);
        form.act(Action::Transparency(50), &mut pill);
        assert!(form.act(Action::Reset, &mut pill).changed);
        assert_eq!(pill, Pill::default());
        assert_eq!(form.editing, None);
    }
}
