//! How the pill looks: its colours, its measures and its drawing. The pill
//! and its preview in the Settings both draw with this, so they cannot
//! differ. No platform code here.

use iced::widget::canvas::{self, Frame, Path, Stroke, Text};
use iced::{Color, Pixels, Point, Size, alignment};

use crate::meter::{BARS, Bars};
use crate::settings::{Pill, PillColor, PillSize};

/// The measures of the medium pill. The other sizes scale all of them.
const WIDTH: f32 = 160.0;
const HEIGHT: f32 = 44.0;
const OUTLINE: f32 = 2.0;
const TEXT: f32 = 13.0;
const BAR_WIDTH: f32 = 3.0;
const BAR_STEP: f32 = 7.0;
const BAR_MAX_HEIGHT: f32 = 26.0;
/// The part of the pill, on the right, that cancels when clicked.
const CANCEL_WIDTH: f32 = 26.0;

/// The distance to the edge of the screen, the same for all sizes.
pub const MARGIN: i32 = 24;

/// What the pill shows.
pub enum Content<'a> {
    /// `live` is false while the mic is not open yet.
    Bars {
        bars: &'a Bars,
        live: bool,
    },
    /// A few words that are not an error.
    Notice(&'a str),
    Failed(&'a str),
}

/// Where the pointer is.
#[derive(Clone, Copy, PartialEq)]
pub enum Pointer {
    Away,
    /// On the pill, where a click does nothing.
    Over,
    /// On the bars, where a click ends the recording.
    OnBars,
    OnCancel,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Palette {
    pub background: Color,
    pub outline: Color,
    /// The bars and the words.
    pub ink: Color,
    /// The bars before the mic is open, and the cross.
    pub muted: Color,
    /// Behind what the pointer is on.
    pub hover: Color,
    pub error: Color,
}

const fn rgb(hex: u32) -> Color {
    Color::from_rgb8((hex >> 16) as u8, (hex >> 8) as u8, hex as u8)
}

impl Palette {
    const CREAM: Self = Self {
        background: rgb(0xfbf5e6),
        outline: rgb(0x2b2722),
        ink: rgb(0x2b2722),
        muted: rgb(0x8a8275),
        hover: rgb(0xeae1cc),
        error: rgb(0xc02b2b),
    };

    const GRAPHITE: Self = Self {
        background: rgb(0x242220),
        outline: rgb(0x5a544b),
        ink: rgb(0xfbf5e6),
        muted: rgb(0x9c9486),
        hover: rgb(0x3a3632),
        error: rgb(0xff7b72),
    };

    const OCEAN: Self = Self {
        background: rgb(0x17324a),
        outline: rgb(0x45698a),
        ink: rgb(0xe4f0f8),
        muted: rgb(0x8aa7bd),
        hover: rgb(0x23455f),
        error: rgb(0xff9288),
    };

    const FOREST: Self = Self {
        background: rgb(0x1f3a2f),
        outline: rgb(0x4d7662),
        ink: rgb(0xe9f3e7),
        muted: rgb(0x93b09f),
        hover: rgb(0x2c4d3f),
        error: rgb(0xff9a8a),
    };

    const ROSE: Self = Self {
        background: rgb(0xfbe9e6),
        outline: rgb(0x6e2c3c),
        ink: rgb(0x6e2c3c),
        muted: rgb(0x9f747c),
        hover: rgb(0xf3d6d2),
        error: rgb(0xb8262b),
    };

    const LAVENDER: Self = Self {
        background: rgb(0xedeafb),
        outline: rgb(0x3f3470),
        ink: rgb(0x3f3470),
        muted: rgb(0x8078a8),
        hover: rgb(0xddd8f4),
        error: rgb(0xb8282d),
    };

    /// `dark` tells what the desktop is, which only Auto asks about.
    pub const fn of(color: PillColor, dark: bool) -> Self {
        match color {
            PillColor::Auto if dark => Self::GRAPHITE,
            PillColor::Auto | PillColor::Cream => Self::CREAM,
            PillColor::Graphite => Self::GRAPHITE,
            PillColor::Ocean => Self::OCEAN,
            PillColor::Forest => Self::FOREST,
            PillColor::Rose => Self::ROSE,
            PillColor::Lavender => Self::LAVENDER,
        }
    }
}

/// The colours and the size of one pill.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Look {
    pub palette: Palette,
    /// 1 for the medium pill.
    scale: f32,
}

impl Look {
    pub const fn new(pill: Pill, dark: bool) -> Self {
        Self {
            palette: Palette::of(pill.color, dark),
            // Whole pixels for the width and the height of every size.
            scale: match pill.size {
                PillSize::Small => 0.75,
                PillSize::Medium => 1.0,
                PillSize::Large => 1.25,
            },
        }
    }

    pub fn size(&self) -> Size {
        Size::new(WIDTH * self.scale, HEIGHT * self.scale)
    }

    /// Whether a point this far from the left of the pill is on the part
    /// that cancels.
    pub fn is_on_cancel(&self, x: f32, pill: Size) -> bool {
        x >= pill.width - CANCEL_WIDTH * self.scale
    }

    /// Draws the pill at the top left of the frame. `size` is its real
    /// size, which is that of `size()` unless the desktop made it another.
    pub fn draw(&self, frame: &mut Frame, size: Size, content: Content, pointer: Pointer) {
        let palette = &self.palette;
        let scale = self.scale;

        // Paints nothing, but tells the renderer to paint the whole pill
        // again. It paints only where shapes lie, and it counts an outline
        // without its outer half, which a small or a large pill then loses
        // when the pointer comes.
        frame.fill_rectangle(Point::ORIGIN, size, Color::TRANSPARENT);

        let outline = OUTLINE * scale;
        let shape = Path::rounded_rectangle(
            Point::new(outline / 2.0, outline / 2.0),
            Size::new(size.width - outline, size.height - outline),
            ((size.height - outline) / 2.0).into(),
        );
        frame.fill(&shape, palette.background);
        let stroke = Stroke::default()
            .with_width(outline)
            .with_color(palette.outline);
        frame.stroke(&shape, stroke);

        if pointer == Pointer::OnBars {
            let inset = 5.0 * scale;
            let height = size.height - 2.0 * inset;
            let area = Path::rounded_rectangle(
                Point::new(inset, inset),
                Size::new(size.width - 2.0 * inset, height),
                (height / 2.0).into(),
            );
            frame.fill(&area, palette.hover);
        }

        match content {
            Content::Bars { bars, live } => self.draw_bars(frame, size, bars, live),
            Content::Notice(words) => self.draw_words(frame, size, words, palette.ink),
            Content::Failed(words) => self.draw_words(frame, size, words, palette.error),
        }
        if pointer != Pointer::Away {
            self.draw_cancel(frame, size, pointer == Pointer::OnCancel);
        }
    }

    fn draw_words(&self, frame: &mut Frame, size: Size, words: &str, color: Color) {
        frame.fill_text(Text {
            content: words.into(),
            position: Point::new(size.width / 2.0, size.height / 2.0),
            color,
            size: Pixels(TEXT * self.scale),
            align_x: alignment::Horizontal::Center.into(),
            align_y: alignment::Vertical::Center,
            ..Text::default()
        });
    }

    fn draw_bars(&self, frame: &mut Frame, size: Size, bars: &Bars, live: bool) {
        let (bar_width, step) = (BAR_WIDTH * self.scale, BAR_STEP * self.scale);
        let middle = size.height / 2.0;
        let width = (BARS - 1) as f32 * step + bar_width;
        let left = (size.width - width) / 2.0;
        // Full ink tells the user that the mic is really live.
        let colour = if live {
            self.palette.ink
        } else {
            self.palette.muted
        };
        for (i, height) in bars.heights().iter().enumerate() {
            let height = (height * BAR_MAX_HEIGHT * self.scale).max(bar_width);
            let bar = Path::rounded_rectangle(
                Point::new(left + i as f32 * step, middle - height / 2.0),
                Size::new(bar_width, height),
                (bar_width / 2.0).into(),
            );
            frame.fill(&bar, colour);
        }
    }

    fn draw_cancel(&self, frame: &mut Frame, size: Size, hovered: bool) {
        let scale = self.scale;
        let centre = Point::new(
            size.width - (CANCEL_WIDTH / 2.0 + 4.0) * scale,
            size.height / 2.0,
        );
        let mut colour = self.palette.muted;
        if hovered {
            frame.fill(&Path::circle(centre, 9.0 * scale), self.palette.hover);
            colour = self.palette.error;
        }
        let arm = 3.5 * scale;
        let cross = Path::new(|path| {
            path.move_to(Point::new(centre.x - arm, centre.y - arm));
            path.line_to(Point::new(centre.x + arm, centre.y + arm));
            path.move_to(Point::new(centre.x + arm, centre.y - arm));
            path.line_to(Point::new(centre.x - arm, centre.y + arm));
        });
        let stroke = Stroke::default()
            .with_width(1.5 * scale)
            .with_color(colour)
            .with_line_cap(canvas::LineCap::Round);
        frame.stroke(&cross, stroke);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::settings::PillPosition;

    const COLORS: [PillColor; 7] = [
        PillColor::Auto,
        PillColor::Cream,
        PillColor::Graphite,
        PillColor::Ocean,
        PillColor::Forest,
        PillColor::Rose,
        PillColor::Lavender,
    ];

    fn pill(color: PillColor, size: PillSize) -> Pill {
        Pill {
            color,
            size,
            position: PillPosition::Bottom,
        }
    }

    /// How far apart two colours are for the eye, from 1 to 21, as WCAG
    /// counts it.
    fn contrast(a: Color, b: Color) -> f32 {
        let light = |color: Color| {
            let linear = |channel: f32| {
                if channel <= 0.04045 {
                    channel / 12.92
                } else {
                    ((channel + 0.055) / 1.055).powf(2.4)
                }
            };
            0.2126 * linear(color.r) + 0.7152 * linear(color.g) + 0.0722 * linear(color.b)
        };
        let (a, b) = (light(a), light(b));
        (a.max(b) + 0.05) / (a.min(b) + 0.05)
    }

    #[test]
    fn auto_follows_the_desktop_and_the_others_do_not() {
        assert_eq!(Palette::of(PillColor::Auto, false), Palette::CREAM);
        assert_eq!(Palette::of(PillColor::Auto, true), Palette::GRAPHITE);
        for color in &COLORS[1..] {
            assert_eq!(Palette::of(*color, false), Palette::of(*color, true));
        }
    }

    #[test]
    fn every_colour_can_be_read() {
        for color in COLORS {
            for dark in [false, true] {
                let palette = Palette::of(color, dark);
                let on = |ink, ground| contrast(ink, ground);
                assert!(on(palette.ink, palette.background) >= 7.0, "{color:?}");
                assert!(on(palette.ink, palette.hover) >= 7.0, "{color:?}");
                assert!(on(palette.error, palette.background) >= 4.5, "{color:?}");
                assert!(on(palette.muted, palette.background) >= 3.3, "{color:?}");
                assert!(on(palette.outline, palette.background) >= 1.9, "{color:?}");
            }
        }
    }

    #[test]
    fn the_medium_pill_has_todays_size_and_the_others_whole_pixels() {
        let size = |size| Look::new(pill(PillColor::Auto, size), false).size();
        assert_eq!(size(PillSize::Small), Size::new(120.0, 33.0));
        assert_eq!(size(PillSize::Medium), Size::new(160.0, 44.0));
        assert_eq!(size(PillSize::Large), Size::new(200.0, 55.0));
    }

    #[test]
    fn the_right_end_cancels_in_every_size() {
        for size in [PillSize::Small, PillSize::Medium, PillSize::Large] {
            let look = Look::new(pill(PillColor::Auto, size), false);
            let pill = look.size();
            assert!(look.is_on_cancel(pill.width - 1.0, pill));
            assert!(look.is_on_cancel(pill.width * 0.85, pill));
            assert!(!look.is_on_cancel(pill.width * 0.8, pill));
            assert!(!look.is_on_cancel(0.0, pill));
        }
    }
}
