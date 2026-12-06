// SPDX-License-Identifier: GPL-3.0-only
#[derive(Clone, Copy, Debug, Default, PartialEq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct Point {
    pub x: Dp,
    pub y: Dp,
}

impl Point {
    #[must_use]
    pub const fn new(x: Dp, y: Dp) -> Self {
        Self { x, y }
    }

    #[must_use]
    pub fn offset(self, x: Dp, y: Dp) -> Self {
        Self::new(self.x + x, self.y + y)
    }

    #[must_use]
    pub fn from_px(x: Px, y: Px, density: Density) -> Self {
        Self::new(density.to_dp(x), density.to_dp(y))
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct PlainPoint {
    pub x: f64,
    pub y: f64,
}

impl PlainPoint {
    #[must_use]
    pub const fn new(x: f64, y: f64) -> Self {
        Self { x, y }
    }
}

mod sealed {
    pub trait Sealed {}

    impl Sealed for super::Point {}

    impl Sealed for super::PlainPoint {}
}

pub trait ContourPoint: sealed::Sealed + Copy + PartialEq + 'static {
    fn coordinates(self) -> [f64; 2];

    fn from_coordinates(coordinates: [f64; 2]) -> Self;

    fn visible_step(pixel: Dp) -> f64;
}

impl ContourPoint for Point {
    fn coordinates(self) -> [f64; 2] {
        [self.x.get(), self.y.get()]
    }

    fn from_coordinates([x, y]: [f64; 2]) -> Self {
        Self::new(Dp::new(x), Dp::new(y))
    }

    fn visible_step(pixel: Dp) -> f64 {
        <Dp as crate::animation::Animatable>::visible_step(pixel)
    }
}

impl ContourPoint for PlainPoint {
    fn coordinates(self) -> [f64; 2] {
        [self.x, self.y]
    }

    fn from_coordinates([x, y]: [f64; 2]) -> Self {
        Self::new(x, y)
    }

    fn visible_step(_pixel: Dp) -> f64 {
        finest_step()
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct FinitePoint {
    pub x: FiniteDp,
    pub y: FiniteDp,
}

impl FinitePoint {
    pub const fn try_new(point: Point) -> Result<Self, NumberError> {
        match (FiniteDp::try_new(point.x), FiniteDp::try_new(point.y)) {
            (Ok(x), Ok(y)) => Ok(Self { x, y }),
            (Err(error), _) | (_, Err(error)) => Err(error),
        }
    }

    #[must_use]
    pub const fn get(self) -> Point {
        Point::new(self.x.get(), self.y.get())
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct Size {
    pub width: Dp,
    pub height: Dp,
}

impl Size {
    pub const ZERO: Self = Self::new(Dp::ZERO, Dp::ZERO);

    #[must_use]
    pub const fn new(width: Dp, height: Dp) -> Self {
        Self { width, height }
    }

    #[must_use]
    pub fn from_px(width: Px, height: Px, density: Density) -> Self {
        Self::new(density.to_dp(width), density.to_dp(height))
    }

    pub fn buffer_size(self, density: Density) -> Result<(u32, u32), NumberError> {
        let size = PixelScale::SQUARE.buffer_size(Viewport::new(self, density))?;
        Ok((size.width, size.height))
    }

    pub fn to_positive(self) -> Result<(PositiveDp, PositiveDp), NumberError> {
        Ok((
            PositiveDp::try_new(self.width)?,
            PositiveDp::try_new(self.height)?,
        ))
    }

    pub fn to_non_negative(self) -> Result<(NonNegativeDp, NonNegativeDp), NumberError> {
        Ok((
            NonNegativeDp::try_new(self.width)?,
            NonNegativeDp::try_new(self.height)?,
        ))
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct PixelSize {
    pub width: u32,
    pub height: u32,
}

impl PixelSize {
    #[must_use]
    pub const fn new(width: u32, height: u32) -> Self {
        Self { width, height }
    }

    #[must_use]
    pub fn signed(self) -> Option<(i32, i32)> {
        Some((
            i32::try_from(self.width).ok()?,
            i32::try_from(self.height).ok()?,
        ))
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Viewport {
    pub size: Size,
    pub density: Density,
}

impl Viewport {
    #[must_use]
    pub const fn new(size: Size, density: Density) -> Self {
        Self { size, density }
    }

    #[must_use]
    pub fn pixel(self) -> Dp {
        self.density.to_dp(Px::new(1.0))
    }
}

impl Default for Viewport {
    fn default() -> Self {
        Self::new(Size::ZERO, Density::ONE)
    }
}

pub static VIEWPORT: Local<Viewport> = Local::new(Viewport::default);

#[derive(Clone, Copy, Debug, Default, PartialEq)]
#[cfg_attr(
    feature = "serde",
    derive(serde::Deserialize),
    serde(try_from = "checked::RectFields")
)]
pub struct Rect {
    pub x: Dp,
    pub y: Dp,
    pub width: Dp,
    pub height: Dp,
}

impl Rect {
    #[must_use]
    pub const fn from_size(size: Size) -> Self {
        Self::new(Dp::ZERO, Dp::ZERO, size.width, size.height)
    }

    #[must_use]
    pub const fn new(x: Dp, y: Dp, width: Dp, height: Dp) -> Self {
        Self {
            x,
            y,
            width,
            height,
        }
    }

    #[must_use]
    pub const fn size(self) -> Size {
        Size::new(self.width, self.height)
    }

    #[must_use]
    pub const fn origin(self) -> Point {
        Point::new(self.x, self.y)
    }

    #[must_use]
    pub fn center(self) -> Point {
        Point::new(self.x + self.width / 2.0, self.y + self.height / 2.0)
    }

    pub fn bounding(points: impl IntoIterator<Item = Point>) -> Option<Self> {
        (points.into_iter())
            .map(|p| Self::new(p.x, p.y, Dp::ZERO, Dp::ZERO))
            .reduce(Self::union)
    }

    #[must_use]
    pub fn union(self, other: Self) -> Self {
        let x = self.x.min(other.x);
        let y = self.y.min(other.y);
        Self::new(
            x,
            y,
            (self.x + self.width).max(other.x + other.width) - x,
            (self.y + self.height).max(other.y + other.height) - y,
        )
    }

    #[must_use]
    pub fn intersection(self, other: Self) -> Option<Self> {
        let x = self.x.max(other.x);
        let y = self.y.max(other.y);
        let width = (self.x + self.width).min(other.x + other.width) - x;
        let height = (self.y + self.height).min(other.y + other.height) - y;
        (width > Dp::ZERO && height > Dp::ZERO).then_some(Self::new(x, y, width, height))
    }

    #[must_use]
    pub fn outset(self, amount: Dp) -> Self {
        Self::new(
            self.x - amount,
            self.y - amount,
            (self.width + amount * 2.0).max(Dp::ZERO),
            (self.height + amount * 2.0).max(Dp::ZERO),
        )
    }

    #[must_use]
    pub fn translated(self, offset: Point) -> Self {
        Self::new(
            self.x + offset.x,
            self.y + offset.y,
            self.width,
            self.height,
        )
    }

    #[must_use]
    pub fn bottom_right(self) -> Point {
        Point::new(self.x + self.width, self.y + self.height)
    }

    #[must_use]
    pub fn contains(self, p: Point) -> bool {
        let end = self.bottom_right();
        p.x >= self.x && p.y >= self.y && p.x < end.x && p.y < end.y
    }

    #[must_use]
    pub fn inside_or_centered_in(self, outer: Self) -> Self {
        let (x, width) = span_inside_or_centered((self.x, self.width), (outer.x, outer.width));
        let (y, height) = span_inside_or_centered((self.y, self.height), (outer.y, outer.height));
        Self::new(x, y, width, height)
    }

    #[must_use]
    pub fn inset(self, i: Insets) -> Self {
        Self::new(
            self.x + i.left,
            self.y + i.top,
            (self.width - i.horizontal()).max(Dp::ZERO),
            (self.height - i.vertical()).max(Dp::ZERO),
        )
    }
}

fn span_inside_or_centered(
    (start, length): (Dp, Dp),
    (outer_start, outer_length): (Dp, Dp),
) -> (Dp, Dp) {
    let inside = start >= outer_start && start + length <= outer_start + outer_length;
    if inside {
        (start, length)
    } else {
        (outer_start + outer_length / 2.0, Dp::ZERO)
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct Insets {
    pub top: Dp,
    pub right: Dp,
    pub bottom: Dp,
    pub left: Dp,
}

impl Insets {
    #[must_use]
    pub const fn all(value: Dp) -> Self {
        Self {
            top: value,
            right: value,
            bottom: value,
            left: value,
        }
    }

    #[must_use]
    pub const fn xy(horizontal: Dp, vertical: Dp) -> Self {
        Self {
            top: vertical,
            right: horizontal,
            bottom: vertical,
            left: horizontal,
        }
    }

    #[must_use]
    pub fn horizontal(self) -> Dp {
        self.left + self.right
    }

    #[must_use]
    pub fn vertical(self) -> Dp {
        self.top + self.bottom
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(crate) struct Scale {
    pub x: f64,
    pub y: f64,
}

impl Scale {
    pub fn between(from: Size, to: Size) -> Self {
        let ratio = |to: Dp, from: Dp| if from > Dp::ZERO { to / from } else { 1.0 };
        Self {
            x: ratio(to.width, from.width),
            y: ratio(to.height, from.height),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Length {
    Dp(Dp),
    Vw(Vw),
    Vh(Vh),
    Pct(Pct),
}

impl Length {
    #[must_use]
    pub fn to_dp(self, extent: Dp, viewport: Size) -> Dp {
        match self {
            Self::Dp(length) => length,
            Self::Vw(percent) => viewport.width * percent.fraction(),
            Self::Vh(percent) => viewport.height * percent.fraction(),
            Self::Pct(percent) => extent * percent.fraction(),
        }
    }
}

impl Default for Length {
    fn default() -> Self {
        Self::Dp(Dp::ZERO)
    }
}

macro_rules! length {
    ($($unit:ident),*) => {$(
        impl From<$unit> for Length {
            fn from(length: $unit) -> Self {
                Self::$unit(length)
            }
        }
    )*};
}

length!(Dp, Vw, Vh, Pct);

mod axis;
mod checked;
mod constraints;
mod pixel_scale;
mod scaled_viewport;

pub use crate::color::Color;
use crate::local::Local;
use crate::output::finest_step;
use crate::units::{
    Density, Dp, FiniteDp, NonNegativeDp, NumberError, Pct, PositiveDp, Px, Vh, Vw,
};
pub use axis::Axis;
pub use checked::{FiniteRect, NonNegativeInsets, NonNegativeSize};
pub use constraints::{Constraints, Span};
pub use pixel_scale::PixelScale;
pub use scaled_viewport::ScaledViewport;

#[cfg(test)]
mod tests;
