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
            SceneItem::Primitive(_) => {}
            SceneItem::BackdropBlur(blur) => {
                let lowering = || DrawError::lowering(CommandKind::BackdropBlur);
                blurred.push(BlurredArea {
                    drawn: (transform.transform_rect_bounds(blur.region.rect))
                        .map_err(lowering())?,
                    reach: (BlurPyramidPlan::plan(blur.sigma, blur.edge_mode, extent))
                        .map_err(lowering())?
                        .reach(),
                });
            }
            SceneItem::Retained(leaf) => {
                collect_blurred_areas(leaf.commands(), transform, extent, blurred)?;
            }
            SceneItem::Scoped {
                scope: SceneScope::Clip(_),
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
                    let drawn = match group.drawn_area(commands, transform)? {
                        DrawnArea::Nothing => None,
                        DrawnArea::Within(area) => Some(area),
                        DrawnArea::Everywhere => Some(PixelRect::from_extent(extent)),
                    };
                    blurred.extend(drawn.map(|drawn| BlurredArea { drawn, reach }));
                }
                collect_blurred_areas(commands, transform, extent, blurred)?;
            }
        }
    }
    Ok(())
}
