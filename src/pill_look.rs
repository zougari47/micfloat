//! How the pill looks: its colours, its measures and its drawing. The pill
//! and its preview in the Settings both draw with this, so they cannot
//! differ. No platform code here.

use std::f32::consts::{PI, TAU};

use iced::widget::canvas::{self, Frame, Path, Stroke, Text};
use iced::{Color, Pixels, Point, Size, alignment};

use crate::meter::{BARS, Bars};
use crate::settings::{Pill, PillAnimation, PillColor, PillSize, Rgb};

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

/// The wave is drawn through this many points.
const WAVE_POINTS: usize = 36;
/// How many waves lie between the two ends of the line.
const WAVES: f32 = 2.5;
/// How many waves pass a place in a second.
const WAVES_PER_SECOND: f32 = 1.1;
const WAVE_WIDTH: f32 = 2.0;
/// A second line behind the first: thinner, flatter and a little late.
const ECHO_WIDTH: f32 = 1.5;
const ECHO_REACH: f32 = 0.6;
const ECHO_LATE: f32 = 0.3;

/// One dot for every two bars, so that it has room to grow.
const DOTS: usize = BARS / 2;
/// How wide a dot is in silence, and for the loudest voice.
const DOT_MIN: f32 = 4.0;
const DOT_MAX: f32 = 13.0;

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
    /// The words.
    pub ink: Color,
    /// The bars, the wave or the dots while the mic is open.
    pub bars: Color,
    /// The same before the mic is open, and the cross.
    pub muted: Color,
    /// Behind what the pointer is on.
    pub hover: Color,
    pub error: Color,
}

const fn rgb(hex: u32) -> Color {
    Color::from_rgb8((hex >> 16) as u8, (hex >> 8) as u8, hex as u8)
}

/// A colour of the settings as a colour to draw with.
pub fn color(rgb: Rgb) -> Color {
    Color::from_rgb8(rgb.0, rgb.1, rgb.2)
}

/// How far apart two colours are for the eye, from 1 to 21, as WCAG counts
/// it. Text wants 4.5, and 7 reads with ease.
pub fn contrast(a: Color, b: Color) -> f32 {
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

/// The colour that is `share` of the way from one colour to another.
fn mix(from: Color, to: Color, share: f32) -> Color {
    let channel = |from: f32, to: f32| from + (to - from) * share;
    Color::from_rgb(
        channel(from.r, to.r),
        channel(from.g, to.g),
        channel(from.b, to.b),
    )
}

/// The first colour on the way from one colour to another, from `start` of
/// the way on, that is good enough. If none is, the colour at the end.
fn first_toward(from: Color, to: Color, start: f32, good: impl Fn(Color) -> bool) -> Color {
    let mut share = start;
    while share < 1.0 {
        let colour = mix(from, to, share);
        if good(colour) {
            return colour;
        }
        share += 0.05;
    }
    to
}

impl Palette {
    const CREAM: Self = Self {
        background: rgb(0xfbf5e6),
        outline: rgb(0x2b2722),
        ink: rgb(0x2b2722),
        bars: rgb(0x2b2722),
        muted: rgb(0x8a8275),
        hover: rgb(0xeae1cc),
        error: rgb(0xc02b2b),
    };

    const GRAPHITE: Self = Self {
        background: rgb(0x242220),
        outline: rgb(0x5a544b),
        ink: rgb(0xfbf5e6),
        bars: rgb(0xfbf5e6),
        muted: rgb(0x9c9486),
        hover: rgb(0x3a3632),
        error: rgb(0xff7b72),
    };

    const OCEAN: Self = Self {
        background: rgb(0x17324a),
        outline: rgb(0x45698a),
        ink: rgb(0xe4f0f8),
        bars: rgb(0xe4f0f8),
        muted: rgb(0x8aa7bd),
        hover: rgb(0x23455f),
        error: rgb(0xff9288),
    };

    const FOREST: Self = Self {
        background: rgb(0x1f3a2f),
        outline: rgb(0x4d7662),
        ink: rgb(0xe9f3e7),
        bars: rgb(0xe9f3e7),
        muted: rgb(0x93b09f),
        hover: rgb(0x2c4d3f),
        error: rgb(0xff9a8a),
    };

    const ROSE: Self = Self {
        background: rgb(0xfbe9e6),
        outline: rgb(0x6e2c3c),
        ink: rgb(0x6e2c3c),
        bars: rgb(0x6e2c3c),
        muted: rgb(0x9f747c),
        hover: rgb(0xf3d6d2),
        error: rgb(0xb8262b),
    };

    const LAVENDER: Self = Self {
        background: rgb(0xedeafb),
        outline: rgb(0x3f3470),
        ink: rgb(0x3f3470),
        bars: rgb(0x3f3470),
        muted: rgb(0x8078a8),
        hover: rgb(0xddd8f4),
        error: rgb(0xb8282d),
    };

    /// The colours of the chosen pill, all of them solid. `dark` tells what
    /// the desktop is, which only Auto asks about.
    pub fn of(pill: &Pill, dark: bool) -> Self {
        match pill.color {
            PillColor::Auto if dark => Self::GRAPHITE,
            PillColor::Auto | PillColor::Cream => Self::CREAM,
            PillColor::Graphite => Self::GRAPHITE,
            PillColor::Ocean => Self::OCEAN,
            PillColor::Forest => Self::FOREST,
            PillColor::Rose => Self::ROSE,
            PillColor::Lavender => Self::LAVENDER,
            PillColor::Custom => Self::custom(pill.custom_background, pill.custom_bars),
        }
    }

    /// The user's own background and bars. All the other colours are worked
    /// out from the background, so that they can be read on whatever it is.
    fn custom(background: Rgb, bars: Rgb) -> Self {
        let background = color(background);
        let on_ground = |colour| contrast(colour, background);
        // Dark words on a light background and light ones on a dark one.
        let (near, far) = if on_ground(Color::BLACK) >= on_ground(Color::WHITE) {
            (Color::BLACK, Color::WHITE)
        } else {
            (Color::WHITE, Color::BLACK)
        };
        // A little of the background stays in the words, as in the themes. A
        // background of a middle tone leaves no room for that.
        let ink = first_toward(background, near, 0.8, |colour| on_ground(colour) >= 7.0);
        let muted = first_toward(background, ink, 0.5, |colour| on_ground(colour) >= 3.3);
        let outline = if near == Color::BLACK {
            ink
        } else {
            first_toward(background, ink, 0.25, |colour| on_ground(colour) >= 2.0)
        };
        // Towards the words, unless that would make them hard to read.
        let hover = mix(
            background,
            if on_ground(ink) >= 6.0 { near } else { far },
            0.09,
        );
        // Red where red can be read, and else the colour of the words.
        let error = [0xc02b2b, 0xff7b72, 0x8f1616, 0xffb4ac]
            .into_iter()
            .map(rgb)
            .find(|red| on_ground(*red) >= 4.5)
            .unwrap_or(ink);
        Self {
            background,
            outline,
            ink,
            bars: color(bars),
            muted,
            hover,
            error,
        }
    }
}

/// The colours, the size and the animation of one pill.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Look {
    pub palette: Palette,
    animation: PillAnimation,
    /// 1 for the medium pill.
    scale: f32,
}

impl Look {
    pub fn new(pill: Pill, dark: bool) -> Self {
        let mut palette = Palette::of(&pill, dark);
        // Only the background lets the desktop through. The outline and what
        // is in the pill stay solid, so the pill is found at once.
        let opacity = pill.transparency.opacity();
        palette.background.a = opacity;
        palette.hover.a = opacity;
        Self {
            palette,
            animation: pill.animation,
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
            Content::Bars { bars, live } => {
                // The full colour tells the user that the mic is really live.
                let colour = if live { palette.bars } else { palette.muted };
                match self.animation {
                    PillAnimation::Bars => self.draw_bars(frame, size, bars, colour),
                    PillAnimation::Wave => self.draw_wave(frame, size, bars, colour, live),
                    PillAnimation::Dots => self.draw_dots(frame, size, bars, colour),
                }
            }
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

    fn draw_bars(&self, frame: &mut Frame, size: Size, bars: &Bars, colour: Color) {
        let (bar_width, step) = (BAR_WIDTH * self.scale, BAR_STEP * self.scale);
        let middle = size.height / 2.0;
        let width = (BARS - 1) as f32 * step + bar_width;
        let left = (size.width - width) / 2.0;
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

    /// A line as wide as the bars, flat in silence. The voice makes waves
    /// run along it, as high as the bars would be at each place.
    fn draw_wave(&self, frame: &mut Frame, size: Size, bars: &Bars, colour: Color, live: bool) {
        let scale = self.scale;
        let width = ((BARS - 1) as f32 * BAR_STEP + BAR_WIDTH) * scale;
        let left = (size.width - width) / 2.0;
        let middle = size.height / 2.0;
        let passed = bars.time() * WAVES_PER_SECOND;
        let line = |reach: f32, late: f32| {
            let point = |index: usize| {
                let along = index as f32 / WAVE_POINTS as f32;
                // Nothing moves at the two ends, which holds the line there.
                let held = (PI * along).sin();
                let swing = bars.swing_at(along) * held * reach * BAR_MAX_HEIGHT / 2.0 * scale;
                let turn = TAU * (along * WAVES - passed + late);
                Point::new(left + along * width, middle - swing * turn.sin())
            };
            Path::new(|path| {
                path.move_to(point(0));
                // Curves from middle to middle of the straight pieces.
                for index in 1..WAVE_POINTS {
                    let (here, next) = (point(index), point(index + 1));
                    let between = Point::new((here.x + next.x) / 2.0, (here.y + next.y) / 2.0);
                    path.quadratic_curve_to(here, between);
                }
                path.line_to(point(WAVE_POINTS));
            })
        };
        let stroke = |width: f32, colour: Color| {
            Stroke::default()
                .with_width(width * scale)
                .with_color(colour)
                .with_line_cap(canvas::LineCap::Round)
                .with_line_join(canvas::LineJoin::Round)
        };
        if live {
            let echo = line(ECHO_REACH, ECHO_LATE);
            frame.stroke(&echo, stroke(ECHO_WIDTH, self.palette.muted));
        }
        frame.stroke(&line(1.0, 0.0), stroke(WAVE_WIDTH, colour));
    }

    /// A row of dots that grow with the voice.
    fn draw_dots(&self, frame: &mut Frame, size: Size, bars: &Bars, colour: Color) {
        let scale = self.scale;
        let step = 2.0 * BAR_STEP * scale;
        let left = (size.width - (DOTS - 1) as f32 * step) / 2.0;
        let middle = size.height / 2.0;
        for (index, pair) in bars.heights().chunks(2).enumerate() {
            // As loud as the louder of the two bars that it stands for.
            let height = pair.iter().copied().fold(0.0, f32::max);
            let width = (DOT_MIN + (DOT_MAX - DOT_MIN) * height) * scale;
            let centre = Point::new(left + index as f32 * step, middle);
            frame.fill(&Path::circle(centre, width / 2.0), colour);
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
    use crate::settings::Transparency;

    /// The themes: every colour but the user's own.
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
            ..Pill::default()
        }
    }

    fn palette(color: PillColor, dark: bool) -> Palette {
        Palette::of(&pill(color, PillSize::Medium), dark)
    }

    fn custom(background: Rgb, bars: Rgb) -> Palette {
        let pill = Pill {
            color: PillColor::Custom,
            custom_background: background,
            custom_bars: bars,
            ..Pill::default()
        };
        Palette::of(&pill, false)
    }

    #[test]
    fn auto_follows_the_desktop_and_the_others_do_not() {
        assert_eq!(palette(PillColor::Auto, false), Palette::CREAM);
        assert_eq!(palette(PillColor::Auto, true), Palette::GRAPHITE);
        for color in COLORS[1..].iter().chain(&[PillColor::Custom]) {
            assert_eq!(palette(*color, false), palette(*color, true));
        }
    }

    #[test]
    fn every_colour_can_be_read() {
        for color in COLORS {
            for dark in [false, true] {
                let palette = palette(color, dark);
                let on = |ink, ground| contrast(ink, ground);
                assert!(on(palette.ink, palette.background) >= 7.0, "{color:?}");
                assert!(on(palette.ink, palette.hover) >= 7.0, "{color:?}");
                assert!(on(palette.error, palette.background) >= 4.5, "{color:?}");
                assert!(on(palette.muted, palette.background) >= 3.3, "{color:?}");
                assert!(on(palette.outline, palette.background) >= 1.9, "{color:?}");
                // In the themes the bars have the colour of the words.
                assert_eq!(palette.bars, palette.ink, "{color:?}");
            }
        }
    }

    #[test]
    fn the_users_own_colours_are_taken_as_they_are() {
        let palette = custom(Rgb(0x1f, 0x2a, 0x44), Rgb(0xff, 0xd1, 0x66));
        assert_eq!(palette.background, rgb(0x1f2a44));
        assert_eq!(palette.bars, rgb(0xffd166));
        // Even bars that cannot be seen: the Pill page warns about those.
        let palette = custom(Rgb(9, 9, 9), Rgb(9, 9, 9));
        assert_eq!(palette.bars, palette.background);
        assert!(contrast(palette.ink, palette.background) >= 7.0);
    }

    #[test]
    fn words_can_be_read_on_any_background_of_the_user() {
        let steps = [0u8, 26, 51, 77, 102, 119, 128, 153, 179, 204, 230, 255];
        let mut weakest: f32 = 21.0;
        for red in steps {
            for green in steps {
                for blue in steps {
                    let ground = Rgb(red, green, blue);
                    // The bars do not change what is worked out.
                    let palette = custom(ground, Rgb(blue, red, green));
                    let on = |ink, ground| contrast(ink, ground);
                    assert_eq!(palette.background, color(ground));
                    assert_eq!(palette.background.a, 1.0);
                    assert!(on(palette.ink, palette.background) >= 4.5, "{ground:?}");
                    assert!(on(palette.ink, palette.hover) >= 4.5, "{ground:?}");
                    assert!(on(palette.error, palette.background) >= 4.5, "{ground:?}");
                    assert!(on(palette.muted, palette.background) >= 3.3, "{ground:?}");
                    assert!(on(palette.outline, palette.background) >= 1.9, "{ground:?}");
                    assert!(on(palette.hover, palette.background) > 1.02, "{ground:?}");
                    weakest = weakest.min(on(palette.ink, palette.background));
                }
            }
        }
        // Black or white on a middle tone is the least there can be.
        assert!(weakest < 7.0);

        // Where there is room for it, the words read with ease, as in the themes.
        for ground in [
            Rgb(0xfb, 0xf5, 0xe6),
            Rgb(0xf4, 0xb8, 0x60),
            Rgb(0x1f, 0x2a, 0x44),
        ] {
            let palette = custom(ground, Rgb(0, 0, 0));
            assert!(
                contrast(palette.ink, palette.background) >= 7.0,
                "{ground:?}"
            );
            // And they keep a little of the background's colour.
            assert!(palette.ink != Color::BLACK && palette.ink != Color::WHITE);
        }
    }

    #[test]
    fn only_the_background_lets_the_desktop_through() {
        for color in COLORS.into_iter().chain([PillColor::Custom]) {
            let solid = Look::new(pill(color, PillSize::Medium), false);
            // Not transparent at all is exactly the pill of before.
            assert_eq!(solid.palette, palette(color, false), "{color:?}");

            let half = Pill {
                transparency: Transparency::new(50),
                ..pill(color, PillSize::Medium)
            };
            let half = Look::new(half, false).palette;
            assert_eq!(half.background.a, 0.5);
            assert_eq!(half.hover.a, 0.5);
            let stay = [half.outline, half.ink, half.bars, half.muted, half.error];
            assert!(stay.iter().all(|colour| colour.a == 1.0), "{color:?}");
            let solid_again = Palette {
                background: Color {
                    a: 1.0,
                    ..half.background
                },
                hover: Color {
                    a: 1.0,
                    ..half.hover
                },
                ..half
            };
            assert_eq!(solid_again, solid.palette, "{color:?}");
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
