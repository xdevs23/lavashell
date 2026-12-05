// SPDX-License-Identifier: GPL-3.0-only
use crate::animation::MotionSpec;
use crate::geometry::Point;
use crate::scene::Drawing;
use crate::shape::Shape;
use crate::units::Fraction;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct HoverEffectInput {
    pub pointer: Point,
    pub presence: Fraction,
}

pub trait HoverEffect {
    fn paint(&self, drawing: &mut Drawing<'_>, shape: &Shape, hover: HoverEffectInput);

    fn presence_motion(&self) -> MotionSpec {
        MotionSpec::Instant
    }
}
