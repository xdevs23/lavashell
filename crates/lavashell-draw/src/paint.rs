// SPDX-License-Identifier: GPL-3.0-only
use crate::blend::BlendMode;
use crate::color::{WorkingColor, WorkingPixel};
use crate::geometry::AffineTransform;
use crate::gradient::GradientSpec;
use std::sync::Arc;

#[derive(Clone, Debug, PartialEq)]
pub enum Brush {
    Solid(WorkingColor),
    Gradient(Arc<GradientSpec>),
}

impl Brush {
    #[must_use]
    pub fn sample(&self, x: f64, y: f64, paint_from_device: AffineTransform) -> WorkingPixel {
        match self {
            Self::Solid(color) => color.to_premultiplied(),
            Self::Gradient(spec) => {
                let (x, y) = paint_from_device.apply(x, y);
                spec.evaluate_at(x, y)
            }
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Paint {
    pub brush: Brush,
    pub blend: BlendMode,
}

impl Paint {
    #[must_use]
    pub const fn solid(color: WorkingColor) -> Self {
        Self {
            brush: Brush::Solid(color),
            blend: BlendMode::SrcOver,
        }
    }

    #[must_use]
    pub fn gradient(spec: Arc<GradientSpec>) -> Self {
        Self {
            brush: Brush::Gradient(spec),
            blend: BlendMode::SrcOver,
        }
    }

    #[must_use]
    pub fn with_blend(self, blend: BlendMode) -> Self {
        Self { blend, ..self }
    }
}
