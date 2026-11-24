// SPDX-License-Identifier: GPL-3.0-only
use super::{Visual, VisualVectors};
use crate::animation::{Animatable, Program, Vector, VectorSpace};
use crate::geometry::{Point, Rect};
use crate::scene::tree::{Presence, PresenceVectors};
use crate::units::Finite;

#[derive(Clone, Copy)]
pub(in crate::view) struct Changing {
    pub moves: bool,
    pub fades: bool,
    pub reshapes: bool,
}

impl Changing {
    pub(super) fn of(program: &Program<Visual>) -> Option<Self> {
        let Program::Target {
            from, to, velocity, ..
        } = program
        else {
            return None;
        };
        let [from, to, velocity] = [from, to, velocity].map(VisualVectors::of);
        let [presence_from, presence_to, presence_velocity] =
            [from.presence, to.presence, velocity.presence].map(PresenceVectors::of);
        let rect = |part: fn(&Vector<4>) -> [Finite; 2]| {
            changes(
                &Vector(part(from.rect)),
                &Vector(part(to.rect)),
                &Vector(part(velocity.rect)),
            )
        };
        let reshapes =
            rect(Rect::vector_size) || changes(from.appearance, to.appearance, velocity.appearance);
        let moves = rect(Rect::vector_position)
            || changes(
                presence_from.offset,
                presence_to.offset,
                presence_velocity.offset,
            )
            || changes(
                presence_from.scale,
                presence_to.scale,
                presence_velocity.scale,
            );
        let fades = changes(
            presence_from.opacity,
            presence_to.opacity,
            presence_velocity.opacity,
        );
        Some(Self {
            moves,
            fades,
            reshapes,
        })
    }
}

fn changes<V: VectorSpace>(from: &V, to: &V, velocity: &V) -> bool {
    from != to || velocity.max_abs() != Finite::ZERO
}

impl VisualVectors<'_> {
    pub fn presenting(&self) -> <(Point, Presence) as Animatable>::Vector {
        (Vector(Rect::vector_position(self.rect)), *self.presence)
    }
}
