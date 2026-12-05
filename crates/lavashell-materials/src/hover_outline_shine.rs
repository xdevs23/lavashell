// SPDX-License-Identifier: GPL-3.0-only
use lavashell_core::prelude::*;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct HoverOutlineShine {
    color: Color,
    radius: PositiveDp,
    width: NonNegativeDp,
    placement: BorderPlacement,
    presence_motion: MotionSpec,
}

impl HoverOutlineShine {
    pub fn new(color: Color, radius: Dp, width: Dp) -> Result<Self, NumberError> {
        Ok(Self {
            color,
            radius: PositiveDp::try_new(radius)?,
            width: NonNegativeDp::try_new(width)?,
            placement: BorderPlacement::Inside,
            presence_motion: MotionSpec::Instant,
        })
    }

    #[must_use]
    pub fn placement(self, placement: BorderPlacement) -> Self {
        Self { placement, ..self }
    }

    #[must_use]
    pub fn presence_motion(self, presence_motion: impl Into<MotionSpec>) -> Self {
        Self {
            presence_motion: presence_motion.into(),
            ..self
        }
    }
}

impl HoverEffect for HoverOutlineShine {
    fn paint(&self, drawing: &mut Drawing<'_>, shape: &Shape, hover: HoverEffectInput) {
        let kind = GradientKind::Radial {
            center: hover.pointer,
            radius: self.radius.get(),
        };
        let shine = (self.color).with_alpha(self.color.alpha() * hover.presence.get());
        let stops = [
            ColorStop::new(0.0, shine),
            ColorStop::new(1.0, shine.with_alpha(0.0)),
        ];
        let stroke = Stroke {
            brush: Gradient::new(kind, stops).into(),
            width: self.width,
            placement: self.placement,
        };
        drawing.stroke(shape.clone(), stroke);
    }

    fn presence_motion(&self) -> MotionSpec {
        self.presence_motion
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_shine_without_a_radius_or_with_a_negative_width_is_refused() {
        for (radius, width) in [(Dp::ZERO, 2.dp()), (40.dp(), (-1).dp())] {
            assert!(HoverOutlineShine::new(Color::WHITE, radius, width).is_err());
        }
    }
}
