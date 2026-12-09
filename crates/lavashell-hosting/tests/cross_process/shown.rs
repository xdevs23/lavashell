// SPDX-License-Identifier: GPL-3.0-only
use crate::TestError;
use lavashell_core::geometry::{Color, Size};
use lavashell_core::units::Dp;
use lavashell_draw::WorkingImage;
use lavashell_test_platform::RecordedFrame;

pub const HOST_SIZE: Size = Size::new(Dp::new(240.0), Dp::new(180.0));
pub const PADDING: Dp = Dp::new(20.0);
pub const GRAFT_SIZE: Size = Size::new(Dp::new(200.0), Dp::new(100.0));
pub const GUEST_BOX: Size = Size::new(Dp::new(100.0), Dp::new(100.0));
pub const STRIP_HEIGHT: Dp = Dp::new(30.0);

const NEUTRAL: Color = Color::rgb(0x0080_8080);
const RED: Color = Color::rgb(0x00E0_2020);
const GREEN: Color = Color::rgb(0x0020_C020);
const BLUE: Color = Color::rgb(0x0020_40E0);

const HOST_BACKGROUND_AT: (u32, u32) = (5, 5);
const ACTIVATED_BOX_AT: (u32, u32) = (70, 70);
const QUIT_BOX_AT: (u32, u32) = (170, 70);
const STRIP_AT: (u32, u32) = (120, 135);
const BROKEN_ICON_CORNER: (u32, u32) = (184, 20);
const BROKEN_ICON_SIDE: u32 = 36;

const DOMINANT_MARGIN: f64 = 0.2;
const DARK_CHANNEL: f64 = 0.05;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tint {
    Red,
    Green,
    Blue,
    Neutral,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum BrokenBoxPaint {
    Dark,
    Amber,
    Neither,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ActivationTint {
    Never,
    Once,
    Twice,
    MoreOften,
}

impl ActivationTint {
    pub fn after(activations: u32) -> Self {
        match activations {
            0 => Self::Never,
            1 => Self::Once,
            2 => Self::Twice,
            _ => Self::MoreOften,
        }
    }

    pub fn color(self) -> Color {
        match self {
            Self::Never => BLUE,
            Self::Once => GREEN,
            Self::Twice => RED,
            Self::MoreOften => NEUTRAL,
        }
    }

    fn of(tint: Tint) -> Option<Self> {
        match tint {
            Tint::Blue => Some(Self::Never),
            Tint::Green => Some(Self::Once),
            Tint::Red => Some(Self::Twice),
            Tint::Neutral => None,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum HostBackground {
    Untouched,
    AfterFunctionKey,
    AfterWheel,
    AfterOtherKey,
}

impl HostBackground {
    pub fn color(self) -> Color {
        match self {
            Self::Untouched => NEUTRAL,
            Self::AfterFunctionKey => GREEN,
            Self::AfterWheel => BLUE,
            Self::AfterOtherKey => RED,
        }
    }

    fn of(tint: Tint) -> Self {
        match tint {
            Tint::Neutral => Self::Untouched,
            Tint::Green => Self::AfterFunctionKey,
            Tint::Blue => Self::AfterWheel,
            Tint::Red => Self::AfterOtherKey,
        }
    }
}

pub fn quit_color(quit: bool) -> Color {
    if quit { RED } else { NEUTRAL }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum GraftShows {
    Guest {
        activations: ActivationTint,
        quit_seen: bool,
    },
    Empty,
    BrokenBox,
    Other,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Shown {
    pub host: HostBackground,
    pub graft: GraftShows,
    pub quit_intercepted: bool,
}

impl Shown {
    pub fn new(host: HostBackground, graft: GraftShows, quit_intercepted: bool) -> Self {
        Self {
            host,
            graft,
            quit_intercepted,
        }
    }
}

impl GraftShows {
    pub fn guest(activations: ActivationTint) -> Self {
        Self::Guest {
            activations,
            quit_seen: false,
        }
    }
}

struct Pixels<'a>(&'a WorkingImage);

impl Pixels<'_> {
    fn channels(&self, (x, y): (u32, u32)) -> Result<[f64; 3], TestError> {
        let range = self.0.extent().pixel_range();
        if !range.columns.contains(&x) || !range.rows.contains(&y) {
            return Err(TestError::OutsideFrame { x, y });
        }
        Ok(self.0.pixel(x, y).color_channels())
    }

    fn tint(&self, at: (u32, u32)) -> Result<Tint, TestError> {
        let [red, green, blue] = self.channels(at)?;
        let dominates = |channel: f64, others: [f64; 2]| {
            others
                .iter()
                .all(|&other| channel > other + DOMINANT_MARGIN)
        };
        Ok(if dominates(red, [green, blue]) {
            Tint::Red
        } else if dominates(green, [red, blue]) {
            Tint::Green
        } else if dominates(blue, [red, green]) {
            Tint::Blue
        } else {
            Tint::Neutral
        })
    }

    fn broken_box_paint(&self, at: (u32, u32)) -> Result<BrokenBoxPaint, TestError> {
        let [red, green, blue] = self.channels(at)?;
        Ok(
            if [red, green, blue]
                .iter()
                .all(|&channel| channel < DARK_CHANNEL)
            {
                BrokenBoxPaint::Dark
            } else if red > green + DOMINANT_MARGIN && green > blue + DOMINANT_MARGIN {
                BrokenBoxPaint::Amber
            } else {
                BrokenBoxPaint::Neither
            },
        )
    }

    fn icon_corner_paint(&self) -> Result<Vec<BrokenBoxPaint>, TestError> {
        let (left, top) = BROKEN_ICON_CORNER;
        (top..top + BROKEN_ICON_SIDE)
            .flat_map(|y| (left..left + BROKEN_ICON_SIDE).map(move |x| (x, y)))
            .map(|at| self.broken_box_paint(at))
            .collect()
    }

    fn graft(&self) -> Result<GraftShows, TestError> {
        if self.broken_box_paint(ACTIVATED_BOX_AT)? == BrokenBoxPaint::Dark
            && self.broken_box_paint(QUIT_BOX_AT)? == BrokenBoxPaint::Dark
            && self.icon_corner_paint()?.contains(&BrokenBoxPaint::Amber)
        {
            return Ok(GraftShows::BrokenBox);
        }
        let quit_seen = match self.tint(QUIT_BOX_AT)? {
            Tint::Neutral => false,
            Tint::Red => true,
            Tint::Green | Tint::Blue => return Ok(GraftShows::Other),
        };
        Ok(match ActivationTint::of(self.tint(ACTIVATED_BOX_AT)?) {
            Some(activations) => GraftShows::Guest {
                activations,
                quit_seen,
            },
            None if !quit_seen => GraftShows::Empty,
            None => GraftShows::Other,
        })
    }
}

pub fn read_shown(image: &WorkingImage) -> Result<Shown, TestError> {
    let pixels = Pixels(image);
    Ok(Shown {
        host: HostBackground::of(pixels.tint(HOST_BACKGROUND_AT)?),
        graft: pixels.graft()?,
        quit_intercepted: pixels.tint(STRIP_AT)? == Tint::Red,
    })
}

pub fn shows(image: &WorkingImage, expected: impl Fn(Shown) -> bool) -> bool {
    read_shown(image).is_ok_and(expected)
}

pub fn states_once_grafted<'a>(
    frames: impl IntoIterator<Item = &'a RecordedFrame>,
) -> Result<Vec<Shown>, TestError> {
    let mut states: Vec<Shown> = Vec::new();
    for frame in frames {
        let shown = read_shown(&frame.decode()?)?;
        let grafted = shown.graft != GraftShows::Empty || !states.is_empty();
        if grafted && states.last() != Some(&shown) {
            states.push(shown);
        }
    }
    Ok(states)
}
