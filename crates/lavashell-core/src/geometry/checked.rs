// SPDX-License-Identifier: GPL-3.0-only
use super::{FinitePoint, Insets, Rect, Size};
#[cfg(feature = "serde")]
use crate::units::Dp;
use crate::units::{NonNegativeDp, NumberError};

#[derive(Clone, Copy, Debug, Default, PartialEq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct NonNegativeSize {
    pub width: NonNegativeDp,
    pub height: NonNegativeDp,
}

impl NonNegativeSize {
    pub fn try_new(size: Size) -> Result<Self, NumberError> {
        let (width, height) = size.to_non_negative()?;
        Ok(Self { width, height })
    }

    #[must_use]
    pub const fn get(self) -> Size {
        Size::new(self.width.get(), self.height.get())
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[cfg_attr(feature = "serde", serde(try_from = "FiniteRectParts"))]
pub struct FiniteRect {
    origin: FinitePoint,
    size: NonNegativeSize,
}

#[cfg(feature = "serde")]
#[derive(serde::Deserialize)]
#[serde(rename = "FiniteRect")]
struct FiniteRectParts {
    origin: FinitePoint,
    size: NonNegativeSize,
}

#[cfg(feature = "serde")]
impl TryFrom<FiniteRectParts> for FiniteRect {
    type Error = NumberError;

    fn try_from(parts: FiniteRectParts) -> Result<Self, NumberError> {
        let unchecked = Self {
            origin: parts.origin,
            size: parts.size,
        };
        Self::try_new(unchecked.get())
    }
}

#[cfg(feature = "serde")]
#[derive(serde::Serialize, serde::Deserialize)]
#[serde(rename = "Rect")]
pub(super) struct RectFields {
    x: Dp,
    y: Dp,
    width: Dp,
    height: Dp,
}

#[cfg(feature = "serde")]
impl TryFrom<RectFields> for Rect {
    type Error = NumberError;

    fn try_from(fields: RectFields) -> Result<Self, NumberError> {
        FiniteRect::try_new(Self::new(fields.x, fields.y, fields.width, fields.height))
            .map(FiniteRect::get)
    }
}

#[cfg(feature = "serde")]
impl serde::Serialize for Rect {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        let checked = FiniteRect::try_new(*self)
            .map_err(serde::ser::Error::custom)?
            .get();
        let fields = RectFields {
            x: checked.x,
            y: checked.y,
            width: checked.width,
            height: checked.height,
        };
        serde::Serialize::serialize(&fields, serializer)
    }
}

impl FiniteRect {
    pub fn try_new(rect: Rect) -> Result<Self, NumberError> {
        let origin = FinitePoint::try_new(rect.origin())?;
        let size = NonNegativeSize::try_new(rect.size())?;
        FinitePoint::try_new(rect.bottom_right()).and(Ok(Self { origin, size }))
    }

    #[must_use]
    pub const fn get(self) -> Rect {
        let origin = self.origin.get();
        let size = self.size.get();
        Rect::new(origin.x, origin.y, size.width, size.height)
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct NonNegativeInsets {
    pub top: NonNegativeDp,
    pub right: NonNegativeDp,
    pub bottom: NonNegativeDp,
    pub left: NonNegativeDp,
}

impl NonNegativeInsets {
    pub fn try_new(insets: Insets) -> Result<Self, NumberError> {
        Ok(Self {
            top: NonNegativeDp::try_new(insets.top)?,
            right: NonNegativeDp::try_new(insets.right)?,
            bottom: NonNegativeDp::try_new(insets.bottom)?,
            left: NonNegativeDp::try_new(insets.left)?,
        })
    }

    #[must_use]
    pub const fn get(self) -> Insets {
        Insets {
            top: self.top.get(),
            right: self.right.get(),
            bottom: self.bottom.get(),
            left: self.left.get(),
        }
    }
}

#[cfg(test)]
mod tests;
