// SPDX-License-Identifier: GPL-3.0-only
use lavashell_core::geometry::{
    FinitePoint, PixelScale, PixelSize, Point, ScaledViewport, Size, Viewport,
};
use lavashell_core::units::{Density, Dp, NumberError, PositiveDp};

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct CanvasLayout {
    pub css_width: f64,
    pub css_height: f64,
    pub device_pixel_ratio: f64,
    pub device_pixels: Option<PixelSize>,
    pub css_line_height: f64,
}

#[derive(Clone, Copy, Debug, PartialEq, thiserror::Error)]
pub enum UnusableLayout {
    #[error("a canvas of {width} by {height} CSS pixels shows nothing")]
    EmptyCanvas {
        width: f64,
        height: f64,
        #[source]
        cause: NumberError,
    },
    #[error("the device pixel ratio {0} gives no density")]
    DevicePixelRatio(f64),
    #[error("the line height of {css_pixels} CSS pixels gives no wheel line")]
    LineHeight {
        css_pixels: f64,
        #[source]
        cause: NumberError,
    },
    #[error("a canvas of {} by {} device pixels has no buffer", .pixels.width, .pixels.height)]
    EmptyDevicePixels {
        pixels: PixelSize,
        #[source]
        cause: NumberError,
    },
    #[error("the canvas does not fit a buffer at its device pixel ratio")]
    BufferSize(#[source] NumberError),
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct CanvasGeometry {
    pub(crate) scaled_viewport: ScaledViewport,
    pub(crate) buffer: PixelSize,
    pub(crate) line_height: PositiveDp,
}

impl TryFrom<CanvasLayout> for CanvasGeometry {
    type Error = UnusableLayout;

    fn try_from(layout: CanvasLayout) -> Result<Self, UnusableLayout> {
        let (width, height) = Size::new(Dp::new(layout.css_width), Dp::new(layout.css_height))
            .to_positive()
            .map_err(|cause| UnusableLayout::EmptyCanvas {
                width: layout.css_width,
                height: layout.css_height,
                cause,
            })?;
        let density = Density::from_scale(layout.device_pixel_ratio)
            .ok_or(UnusableLayout::DevicePixelRatio(layout.device_pixel_ratio))?;
        let line_height =
            PositiveDp::try_new(Dp::new(layout.css_line_height)).map_err(|cause| {
                UnusableLayout::LineHeight {
                    css_pixels: layout.css_line_height,
                    cause,
                }
            })?;
        let viewport = Viewport::new(Size::new(width.get(), height.get()), density);
        let buffer = match layout.device_pixels {
            Some(pixels) => pixels,
            None => covered_device_pixels(viewport)?,
        };
        let scale = PixelScale::filling(viewport, buffer).map_err(|cause| {
            UnusableLayout::EmptyDevicePixels {
                pixels: buffer,
                cause,
            }
        })?;
        Ok(Self {
            scaled_viewport: ScaledViewport { viewport, scale },
            buffer,
            line_height,
        })
    }
}

impl CanvasGeometry {
    pub(crate) fn viewport(&self) -> Viewport {
        self.scaled_viewport.viewport
    }
}

fn covered_device_pixels(viewport: Viewport) -> Result<PixelSize, UnusableLayout> {
    let (width, height) = (viewport.size)
        .buffer_size(viewport.density)
        .map_err(UnusableLayout::BufferSize)?;
    Ok(PixelSize::new(width, height))
}

pub(crate) fn css_point(x: f64, y: f64) -> Option<Point> {
    FinitePoint::try_new(Point::new(Dp::new(x), Dp::new(y)))
        .ok()
        .map(FinitePoint::get)
}

#[cfg(test)]
mod tests;
