// SPDX-License-Identifier: GPL-3.0-only
use super::{Affine, DrawCommand};
use crate::effects::Material;
use crate::geometry::Point;
use crate::shape::Shape;

pub(crate) struct MaterialCommands {
    below: Vec<DrawCommand>,
    enclosing: Vec<DrawCommand>,
}

impl MaterialCommands {
    pub fn of(material: &Material, shape: &Shape, origin: Point) -> Self {
        Self {
            below: below_commands(material, shape, origin).collect(),
            enclosing: enclosing_commands(material, shape, origin).collect(),
        }
    }

    pub fn transformed(self, transform: Affine) -> Self {
        if transform == Affine::IDENTITY {
            return self;
        }
        let wrap = |inner: Vec<DrawCommand>| {
            if inner.is_empty() {
                return inner;
            }
            let open = [DrawCommand::Save, DrawCommand::Transform(transform)];
            open.into_iter()
                .chain(inner)
                .chain([DrawCommand::Restore])
                .collect()
        };
        Self {
            below: wrap(self.below),
            enclosing: wrap(self.enclosing),
        }
    }

    pub fn paint(self, commands: &mut Vec<DrawCommand>, unwind: &mut impl Extend<DrawCommand>) {
        commands.extend(self.below);
        unwind.extend(self.enclosing.into_iter().rev());
    }

    pub fn paint_direct(
        material: &Material,
        shape: &Shape,
        origin: Point,
        commands: &mut Vec<DrawCommand>,
        unwind: &mut impl Extend<DrawCommand>,
    ) {
        commands.extend(below_commands(material, shape, origin));
        unwind.extend(enclosing_commands(material, shape, origin).rev());
    }
}

fn below_commands<'a>(
    material: &'a Material,
    shape: &'a Shape,
    origin: Point,
) -> impl Iterator<Item = DrawCommand> + 'a {
    let shadows = material
        .shadows
        .iter()
        .filter(|s| !s.inset)
        .map(move |shadow| DrawCommand::Shadow {
            shape: shape.clone(),
            shadow: *shadow,
        });
    let backdrop = material.backdrop.map(move |effect| DrawCommand::Backdrop {
        shape: shape.clone(),
        effect,
    });
    let fills = std::iter::once(&material.fill)
        .chain(&material.shading)
        .map(move |brush| DrawCommand::Fill {
            shape: shape.clone(),
            brush: brush.clone().translated(origin),
        });
    shadows.chain(backdrop).chain(fills)
}

fn enclosing_commands<'a>(
    material: &'a Material,
    shape: &'a Shape,
    origin: Point,
) -> impl DoubleEndedIterator<Item = DrawCommand> + 'a {
    let shadows = material
        .shadows
        .iter()
        .filter(|s| s.inset)
        .map(move |shadow| DrawCommand::Shadow {
            shape: shape.clone(),
            shadow: *shadow,
        });
    let border = material
        .border
        .iter()
        .map(move |stroke| DrawCommand::Stroke {
            shape: shape.clone(),
            stroke: stroke.clone().translated(origin),
        });
    shadows.chain(border)
}
