// SPDX-License-Identifier: GPL-3.0-only
use super::{Backdrop, Glass, Material, Shadow, ShapedMaterial, Stroke};
use crate::animation::{Composite, Fading, composite_fields};
use crate::brush::Brush;
use crate::color::{ColorIn, ColorInterpolation};
use crate::geometry::{Color, FinitePoint};
use crate::shape::Corners;
use crate::units::{FiniteDp, NonNegative, NonNegativeDp};

mod brush;

pub use brush::ColorStopParts;
#[cfg(test)]
mod tests;

#[derive(Clone, Debug, PartialEq)]
pub struct Interpolated<T> {
    value: T,
    interpolation: ColorInterpolation,
}

impl<T> Interpolated<T> {
    pub(crate) fn new(value: T, interpolation: ColorInterpolation) -> Self {
        Self {
            value,
            interpolation,
        }
    }

    pub(crate) fn value(&self) -> &T {
        &self.value
    }

    pub(crate) fn into_value(self) -> T {
        self.value
    }

    fn in_space(&self, color: Color) -> ColorIn {
        color.interpolated(self.interpolation)
    }

    fn with_value<U>(&self, value: U) -> Interpolated<U> {
        Interpolated::new(value, self.interpolation)
    }
}

fn transparent(color: Color) -> Color {
    color.with_alpha(0.0)
}

impl Composite for Material {
    type Parts = Interpolated<Material>;

    fn parts(&self) -> Interpolated<Material> {
        Interpolated::new(self.clone(), ColorInterpolation::default())
    }

    fn with_parts(&self, parts: Interpolated<Material>) -> Self {
        parts.value
    }
}

composite_fields! {
    pub struct StrokeParts {
        brush: Interpolated<Brush>,
        width: NonNegativeDp,
    }
}

impl Composite for Interpolated<Stroke> {
    type Parts = StrokeParts;

    fn parts(&self) -> StrokeParts {
        StrokeParts {
            brush: self.with_value(self.value.brush.clone()),
            width: self.value.width,
        }
    }

    fn with_parts(&self, parts: StrokeParts) -> Self {
        self.with_value(Stroke {
            brush: parts.brush.value,
            width: parts.width,
            placement: self.value.placement,
        })
    }
}

impl Fading for Interpolated<Stroke> {
    fn faded(&self) -> Self {
        let parts = self.parts();
        self.with_parts(StrokeParts {
            brush: parts.brush.faded(),
            width: NonNegativeDp::ZERO,
        })
    }
}

composite_fields! {
    pub struct ShadowParts {
        color: ColorIn,
        offset: FinitePoint,
        blur: NonNegativeDp,
        spread: FiniteDp,
    }
}

impl Composite for Interpolated<Shadow> {
    type Parts = ShadowParts;

    fn parts(&self) -> ShadowParts {
        let shadow = &self.value;
        ShadowParts {
            color: self.in_space(shadow.color),
            offset: shadow.offset,
            blur: shadow.blur,
            spread: shadow.spread,
        }
    }

    fn with_parts(&self, parts: ShadowParts) -> Self {
        self.with_value(Shadow {
            color: parts.color.color,
            offset: parts.offset,
            blur: parts.blur,
            spread: parts.spread,
            inset: self.value.inset,
        })
    }
}

impl Fading for Interpolated<Shadow> {
    fn faded(&self) -> Self {
        self.with_value(Shadow {
            color: transparent(self.value.color),
            ..self.value
        })
    }
}

composite_fields! {
    pub struct GlassParts {
        refraction: NonNegativeDp,
        dispersion: NonNegativeDp,
        rim: NonNegative,
    }
}

impl Composite for Glass {
    type Parts = GlassParts;

    fn parts(&self) -> GlassParts {
        GlassParts {
            refraction: self.refraction,
            dispersion: self.dispersion,
            rim: self.rim,
        }
    }

    fn with_parts(&self, parts: GlassParts) -> Self {
        Self {
            refraction: parts.refraction,
            dispersion: parts.dispersion,
            rim: parts.rim,
        }
    }
}

impl Fading for Glass {
    fn faded(&self) -> Self {
        self.with_parts(GlassParts {
            refraction: NonNegativeDp::ZERO,
            dispersion: NonNegativeDp::ZERO,
            rim: NonNegative::ZERO,
        })
    }
}

impl Composite for Backdrop {
    type Parts = (NonNegativeDp, Option<Glass>);

    fn parts(&self) -> (NonNegativeDp, Option<Glass>) {
        (self.blur, self.glass)
    }

    fn with_parts(&self, (blur, glass): (NonNegativeDp, Option<Glass>)) -> Self {
        Self { blur, glass }
    }
}

impl Fading for Backdrop {
    fn faded(&self) -> Self {
        self.with_parts((NonNegativeDp::ZERO, self.glass.as_ref().map(Fading::faded)))
    }
}

composite_fields! {
    pub struct MaterialParts {
        fill: Interpolated<Brush>,
        shading: Option<Interpolated<Brush>>,
        backdrop: Option<Backdrop>,
        border: Option<Interpolated<Stroke>>,
        outer: Vec<Interpolated<Shadow>>,
        inset: Vec<Interpolated<Shadow>>,
    }
}

impl Composite for Interpolated<Material> {
    type Parts = MaterialParts;

    fn parts(&self) -> MaterialParts {
        let material = &self.value;
        let shadows = |inset: bool| {
            let matching = material.shadows.iter().filter(move |s| s.inset == inset);
            matching.map(|shadow| self.with_value(*shadow)).collect()
        };
        MaterialParts {
            fill: self.with_value(material.fill.clone()),
            shading: material.shading.clone().map(|brush| self.with_value(brush)),
            backdrop: material.backdrop,
            border: (material.border.clone()).map(|stroke| self.with_value(stroke)),
            outer: shadows(false),
            inset: shadows(true),
        }
    }

    fn with_parts(&self, parts: MaterialParts) -> Self {
        let (mut outer, mut inset) = (parts.outer.into_iter(), parts.inset.into_iter());
        let mut shadows: Vec<Shadow> = (self.value.shadows.iter())
            .filter_map(|s| if s.inset { inset.next() } else { outer.next() })
            .map(Interpolated::into_value)
            .collect();
        shadows.extend(outer.chain(inset).map(Interpolated::into_value));
        self.with_value(Material {
            fill: parts.fill.value,
            backdrop: parts.backdrop,
            shading: parts.shading.map(Interpolated::into_value),
            border: parts.border.map(Interpolated::into_value),
            shadows,
        })
    }
}

impl Fading for Interpolated<Material> {
    fn faded(&self) -> Self {
        let parts = self.parts();
        let faded =
            |shadows: Vec<Interpolated<Shadow>>| shadows.iter().map(Fading::faded).collect();
        self.with_parts(MaterialParts {
            fill: parts.fill.faded(),
            shading: parts.shading.as_ref().map(Fading::faded),
            backdrop: parts.backdrop.as_ref().map(Fading::faded),
            border: parts.border.as_ref().map(Fading::faded),
            outer: faded(parts.outer),
            inset: faded(parts.inset),
        })
    }
}

impl Composite for Interpolated<ShapedMaterial> {
    type Parts = (Interpolated<Material>, Corners);

    fn parts(&self) -> (Interpolated<Material>, Corners) {
        (
            self.with_value(self.value.material.clone()),
            self.value.corners,
        )
    }

    fn with_parts(&self, (material, corners): (Interpolated<Material>, Corners)) -> Self {
        self.with_value(ShapedMaterial::new(material.value, corners))
    }
}

impl Fading for Interpolated<ShapedMaterial> {
    fn faded(&self) -> Self {
        let (material, corners) = self.parts();
        self.with_parts((material.faded(), corners))
    }
}
