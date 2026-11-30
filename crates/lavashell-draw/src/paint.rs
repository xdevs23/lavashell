// SPDX-License-Identifier: GPL-3.0-only
use crate::blend::BlendMode;
use crate::color::WorkingColor;
use crate::gradient::GradientSpec;
use std::sync::Arc;

#[derive(Clone, Debug, PartialEq)]
pub enum Brush {
    Solid(WorkingColor),
    Gradient(Arc<GradientSpec>),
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
