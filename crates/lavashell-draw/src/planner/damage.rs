// SPDX-License-Identifier: GPL-3.0-only
use crate::DrawError;
use crate::blur::{BlurEdgeMode, BlurPyramidPlan};
use crate::geometry::{AffineTransform, PixelExtent, PixelRect};
use crate::scene::{CommandKind, DrawnArea, SceneCommands, SceneItem, SceneScope};

struct BlurredArea {
    drawn: PixelRect,
    reach: f64,
}

impl BlurredArea {
    fn of(drawn: DrawnArea, reach: f64, extent: PixelExtent) -> Option<Self> {
        let drawn = match drawn {
            DrawnArea::Nothing => return None,
            DrawnArea::Within(area) => area,
            DrawnArea::Everywhere => PixelRect::from_extent(extent),
        };
        (reach > 0.0).then_some(Self { drawn, reach })
    }

    fn redrawn_with(&self, damage: PixelRect, extent: PixelExtent) -> Result<PixelRect, DrawError> {
        if damage
            .grown_within(self.reach, extent)?
            .overlaps(self.drawn)
        {
            Ok(damage.union(self.drawn.grown_within(self.reach, extent)?))
        } else {
            Ok(damage)
        }
    }
}

pub(super) fn damage_closed_under_blurs(
    commands: SceneCommands<'_>,
    requested: PixelRect,
    extent: PixelExtent,
) -> Result<PixelRect, DrawError> {
    let mut blurred = Vec::new();
    collect_blurred_areas(commands, AffineTransform::IDENTITY, extent, &mut blurred)?;
    let mut damage = requested;
    loop {
        let grown =
            (blurred.iter()).try_fold(damage, |grown, area| area.redrawn_with(grown, extent))?;
        if grown == damage {
            return Ok(damage);
        }
        damage = grown;
    }
}

fn collect_blurred_areas(
    commands: SceneCommands<'_>,
    transform: AffineTransform,
    extent: PixelExtent,
    blurred: &mut Vec<BlurredArea>,
) -> Result<(), DrawError> {
    for item in commands.items() {
        match item {
            SceneItem::Primitive(_) | SceneItem::BackdropBlur(_) => {
                if let Some(read) = item.destination_read() {
                    let reach = read.reach_within(extent, transform)?;
                    blurred.extend(BlurredArea::of(item.drawn_area(transform)?, reach, extent));
                }
            }
            SceneItem::Retained(leaf) => {
                collect_blurred_areas(leaf.commands(), transform, extent, blurred)?;
            }
            SceneItem::Scoped {
                scope: SceneScope::Discarded,
                ..
            } => {}
            SceneItem::Scoped {
                scope: SceneScope::Clip(_) | SceneScope::Timed(_),
                commands,
            } => collect_blurred_areas(commands, transform, extent, blurred)?,
            SceneItem::Scoped {
                scope: SceneScope::Transform(inner),
                commands,
            } => {
                let transform = (transform.concat(*inner))
                    .map_err(DrawError::lowering(CommandKind::Transform))?;
                collect_blurred_areas(commands, transform, extent, blurred)?;
            }
            SceneItem::Scoped {
                scope: SceneScope::Group(group),
                commands,
            } => {
                if let Some(sigma) = group.blur {
                    let reach = (BlurPyramidPlan::plan(sigma, BlurEdgeMode::Decal, extent))
                        .map_err(DrawError::lowering(CommandKind::Group))?
                        .reach();
                    let drawn = group.drawn_area(commands, transform)?;
                    blurred.extend(BlurredArea::of(drawn, reach, extent));
                }
                collect_blurred_areas(commands, transform, extent, blurred)?;
            }
        }
    }
    Ok(())
}
