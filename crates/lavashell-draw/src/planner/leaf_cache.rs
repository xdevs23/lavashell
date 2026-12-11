// SPDX-License-Identifier: GPL-3.0-only
use super::{ExecutionPlan, OpenPass};
use crate::DrawError;
use crate::blend::BlendMode;
use crate::geometry::AffineTransform;
use crate::placement::Placement;
use crate::primitive::{LoweringScope, PathCache, PrimitiveOp, normalized_matrix_bits};
use crate::scene::{CommandKind, LeafId, RetainedLeaf, SceneCommands, SceneItem, SceneScope};
use crate::shape::{LocalShapeArena, ShapeArena};
use std::collections::HashMap;
use std::collections::hash_map::Entry;

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
struct LoweredLeafKey {
    id: LeafId,
    transform: [u64; 6],
    blend: BlendMode,
}

#[derive(Debug)]
pub(super) struct CachedLoweredLeaf {
    ops: Vec<PrimitiveOp>,
    shapes: LocalShapeArena,
    culled_count: usize,
    used: bool,
}

#[derive(Debug, Default)]
pub(super) struct LeafLoweringCache {
    entries: HashMap<LoweredLeafKey, CachedLoweredLeaf>,
}

impl LeafLoweringCache {
    pub(super) fn emit_cached(
        &mut self,
        leaf: &RetainedLeaf,
        inside: LoweringScope,
        paths: &mut PathCache,
        plan: &mut ExecutionPlan,
        pass: &OpenPass,
    ) -> Result<(), DrawError> {
        let cached = self.get_or_lower(leaf, inside.transform, inside.blend, paths)?;
        let placement = inside.placement();
        let (shape_base, outline_base) = plan.shapes.append(&cached.shapes);
        plan.culled_count += cached.culled_count;
        for op in &cached.ops {
            plan.push_op(op.rebased(shape_base, outline_base, placement), pass);
        }
        Ok(())
    }

    fn get_or_lower(
        &mut self,
        leaf: &RetainedLeaf,
        transform: AffineTransform,
        blend: BlendMode,
        paths: &mut PathCache,
    ) -> Result<&CachedLoweredLeaf, DrawError> {
        let key = LoweredLeafKey {
            id: leaf.id().clone(),
            transform: normalized_matrix_bits(transform),
            blend,
        };
        match self.entries.entry(key) {
            Entry::Occupied(occupied) => {
                let entry = occupied.into_mut();
                entry.used = true;
                Ok(entry)
            }
            Entry::Vacant(vacant) => {
                let scope = LoweringScope {
                    transform,
                    clip: None,
                    leaf: Some(Placement::ROOT),
                    blend,
                };
                let (shapes, (ops, culled_count)) = LocalShapeArena::build(|shapes| {
                    let mut ops = Vec::new();
                    let mut culled_count = 0;
                    lower_leaf_commands(
                        leaf.commands(),
                        scope,
                        shapes,
                        paths,
                        &mut ops,
                        &mut culled_count,
                    )?;
                    Ok((ops, culled_count))
                })?;
                Ok(vacant.insert(CachedLoweredLeaf {
                    ops,
                    shapes,
                    culled_count,
                    used: true,
                }))
            }
        }
    }

    pub(super) fn forget_unused(&mut self) {
        self.entries
            .retain(|_, cached| std::mem::take(&mut cached.used));
    }
}

pub(super) fn is_cacheable_leaf(commands: SceneCommands<'_>) -> bool {
    commands.items().all(|item| match item {
        SceneItem::Primitive(_) => true,
        SceneItem::Scoped {
            scope: SceneScope::Clip(_) | SceneScope::Transform(_),
            commands,
        } => is_cacheable_leaf(commands),
        SceneItem::Scoped {
            scope: SceneScope::Group(_) | SceneScope::Timed(_) | SceneScope::Discarded,
            ..
        }
        | SceneItem::BackdropBlur(_)
        | SceneItem::Retained(_) => false,
    })
}

fn lower_leaf_commands(
    commands: SceneCommands<'_>,
    scope: LoweringScope,
    shapes: &mut ShapeArena,
    paths: &mut PathCache,
    ops: &mut Vec<PrimitiveOp>,
    culled_count: &mut usize,
) -> Result<(), DrawError> {
    for item in commands.items() {
        match item {
            SceneItem::Primitive(primitive) => {
                if let Some(op) = PrimitiveOp::lower(primitive, scope, shapes, paths)? {
                    ops.push(op);
                }
            }
            SceneItem::Scoped {
                scope: SceneScope::Clip(clip),
                commands,
            } => {
                let clipped = scope
                    .clipped_by(clip, shapes, paths)
                    .map_err(DrawError::lowering(CommandKind::Clip))?;
                if let Some(clipped) = clipped {
                    lower_leaf_commands(commands, clipped, shapes, paths, ops, culled_count)?;
                } else {
                    *culled_count += 1;
                }
            }
            SceneItem::Scoped {
                scope: SceneScope::Transform(inner),
                commands,
            } => {
                let transform = scope
                    .transform
                    .concat(*inner)
                    .map_err(DrawError::lowering(CommandKind::Transform))?;
                lower_leaf_commands(
                    commands,
                    LoweringScope { transform, ..scope },
                    shapes,
                    paths,
                    ops,
                    culled_count,
                )?;
            }
            SceneItem::Scoped {
                scope: SceneScope::Group(_) | SceneScope::Timed(_) | SceneScope::Discarded,
                ..
            }
            | SceneItem::BackdropBlur(_)
            | SceneItem::Retained(_) => {}
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::color::WorkingColor;
    use crate::field::{FieldArea, FieldMember, RoundedBox, UnionField};
    use crate::geometry::{CornerRadii, PixelExtent, PixelRect, RoundedRect};
    use crate::paint::Paint;
    use crate::planner::FramePlanner;
    use crate::scalar::{NonNegativeScalar, UnitInterval};
    use crate::scene::{FrameSession, Group};
    use std::sync::Arc;

    fn sample_cards() -> Result<(RetainedLeaf, RetainedLeaf), DrawError> {
        let card = RoundedRect::new(
            PixelRect::from_origin_size(0.0, 0.0, 40.0, 20.0)?,
            CornerRadii::uniform(6.0)?,
        );
        let inner_clip = RoundedRect::new(
            PixelRect::from_origin_size(2.0, 2.0, 36.0, 16.0)?,
            CornerRadii::uniform(4.0)?,
        );
        let pill = RoundedRect::new(
            PixelRect::from_origin_size(4.0, 4.0, 28.0, 10.0)?,
            CornerRadii::uniform(5.0)?,
        );
        let red = Paint::solid(WorkingColor::from_srgb_u8(200, 60, 80, 255));
        let blue = Paint::solid(WorkingColor::from_srgb_u8(60, 100, 210, 255));
        let top_leaf = RetainedLeaf::record(|leaf| leaf.fill_rounded_rect(card, red.clone()))?;
        let tracked_leaf = RetainedLeaf::record(|leaf| {
            leaf.fill_rounded_rect(card, red.clone());
            leaf.clipped(inner_clip, |clipped| {
                clipped.fill_rounded_rect(pill, blue.clone());
            });
        })?;
        Ok((top_leaf, tracked_leaf))
    }

    #[test]
    fn cached_leaf_lowering_matches_fresh_planning_across_scroll_and_culling()
    -> Result<(), DrawError> {
        let (top_leaf, tracked_leaf) = sample_cards()?;
        let below = AffineTransform::translation(0.0, 24.0)?;
        let extent = PixelExtent::new(128, 128)?;
        let scale = AffineTransform::scale(3.5, 3.5)?;
        let mut session = FrameSession::default();
        let mut cached_planner = FramePlanner::default();

        for (include_top, scroll_px) in
            [(true, 0.0), (true, -17.0), (false, -43.0), (false, -500.0)]
        {
            let shift = AffineTransform::translation(0.0, scroll_px)?.concat(scale)?;
            let mut draft = session.begin(extent);
            draft.draw(|frame| {
                frame.transformed(shift, |scrolled| {
                    if include_top {
                        scrolled.place_retained(&top_leaf);
                    }
                    scrolled.transformed(below, |placed| placed.place_retained(&tracked_leaf));
                });
            });
            let scene = draft.finish_borrowed();
            let cached_plan = cached_planner.plan(scene)?;
            let fresh_plan = FramePlanner::default().plan(scene)?;
            assert_eq!(cached_plan, fresh_plan);
        }

        assert_eq!(cached_planner.scratch.leaves.entries.len(), 0);
        Ok(())
    }

    #[test]
    fn cached_leaf_lowering_matches_fresh_planning_under_enclosing_clip_and_offscreen_group()
    -> Result<(), DrawError> {
        let (top_leaf, tracked_leaf) = sample_cards()?;
        let viewport_clip = RoundedRect::new(
            PixelRect::from_origin_size(4.0, 4.0, 120.0, 120.0)?,
            CornerRadii::uniform(10.0)?,
        );
        let below = AffineTransform::translation(0.0, 26.0)?;
        let translucent = Group::with_opacity(UnitInterval::new(0.6)?);
        let extent = PixelExtent::new(128, 128)?;
        let mut session = FrameSession::default();
        let mut cached_planner = FramePlanner::default();

        for (in_group, scroll_y, expected_cached) in [
            (false, 0.0, 2),
            (false, -14.0, 2),
            (true, -14.0, 2),
            (true, -20.0, 2),
            (true, -30.0, 1),
        ] {
            let shift = AffineTransform::translation(8.0, 8.0 + scroll_y)?;
            let mut draft = session.begin(extent);
            draft.draw(|frame| {
                frame.clipped(viewport_clip, |clipped| {
                    let place = |target: &mut crate::scene::LeafDraft| {
                        target.transformed(shift, |scrolled| {
                            scrolled.place_retained(&top_leaf);
                            scrolled
                                .transformed(below, |placed| placed.place_retained(&tracked_leaf));
                        });
                    };
                    if in_group {
                        clipped.grouped(translucent.clone(), place);
                    } else {
                        place(clipped);
                    }
                });
            });
            let scene = draft.finish_borrowed();
            let cached_plan = cached_planner.plan(scene)?;
            let fresh_plan = FramePlanner::default().plan(scene)?;
            assert_eq!(cached_plan, fresh_plan);
            assert_eq!(cached_planner.scratch.leaves.entries.len(), expected_cached);
        }
        Ok(())
    }

    #[test]
    fn leaf_with_foldable_opacity_group_matches_fresh_planning_unclipped_and_clipped()
    -> Result<(), DrawError> {
        let left = RoundedRect::sharp(PixelRect::from_origin_size(0.0, 0.0, 16.0, 16.0)?);
        let right = RoundedRect::sharp(PixelRect::from_origin_size(24.0, 0.0, 16.0, 16.0)?);
        let paint = Paint::solid(WorkingColor::from_srgb_u8(180, 90, 60, 255));
        let translucent = Group::with_opacity(UnitInterval::new(0.5)?);
        let foldable_leaf = RetainedLeaf::record(|leaf| {
            leaf.grouped(translucent.clone(), |group| {
                group.fill_rounded_rect(left, paint.clone());
                group.fill_rounded_rect(right, paint.clone());
            });
        })?;
        let clip = RoundedRect::new(
            PixelRect::from_origin_size(0.0, 0.0, 80.0, 80.0)?,
            CornerRadii::uniform(8.0)?,
        );
        let extent = PixelExtent::new(128, 128)?;
        let mut session = FrameSession::default();
        let mut cached_planner = FramePlanner::default();

        for (outer_clip, offset_y) in [(None, 10.0), (Some(clip), 10.0), (None, 24.0)] {
            let shift = AffineTransform::translation(8.0, offset_y)?;
            let mut draft = session.begin(extent);
            draft.draw(|frame| {
                let place = |target: &mut crate::scene::LeafDraft| {
                    target.transformed(shift, |moved| moved.place_retained(&foldable_leaf));
                };
                match outer_clip {
                    Some(outer) => frame.clipped(outer, place),
                    None => place(frame),
                }
            });
            let scene = draft.finish_borrowed();
            let cached_plan = cached_planner.plan(scene)?;
            let fresh_plan = FramePlanner::default().plan(scene)?;
            assert_eq!(cached_plan, fresh_plan);
            let folded = cached_plan.metrics().folded_groups;
            assert_eq!(folded, usize::from(outer_clip.is_none()));
        }
        Ok(())
    }

    #[test]
    fn cached_leaf_with_union_field_shifts_member_ring_ids_and_matches_fresh_planning()
    -> Result<(), DrawError> {
        let box_rect = RoundedRect::new(
            PixelRect::from_origin_size(0.0, 0.0, 24.0, 16.0)?,
            CornerRadii::uniform(4.0)?,
        );
        let field = Arc::new(UnionField::new(
            FieldMember::Rounded(RoundedBox::of(&box_rect)?),
            Vec::new(),
            NonNegativeScalar::new(2.0)?,
        )?);
        let paint = Paint::solid(WorkingColor::from_srgb_u8(90, 180, 140, 255));
        let top_leaf =
            RetainedLeaf::record(|leaf| leaf.fill_rounded_rect(box_rect, paint.clone()))?;
        let field_leaf =
            RetainedLeaf::record(|leaf| leaf.fill_field(field, FieldArea::INSIDE, paint.clone()))?;
        let extent = PixelExtent::new(128, 128)?;
        let below = AffineTransform::translation(0.0, 30.0)?;
        let mut session = FrameSession::default();
        let mut cached_planner = FramePlanner::default();

        for (include_top, offset_y) in [(true, 8.0), (false, 20.0)] {
            let shift = AffineTransform::translation(8.0, offset_y)?;
            let mut draft = session.begin(extent);
            draft.draw(|frame| {
                frame.transformed(shift, |moved| {
                    if include_top {
                        moved.place_retained(&top_leaf);
                    }
                    moved.transformed(below, |placed| placed.place_retained(&field_leaf));
                });
            });
            let scene = draft.finish_borrowed();
            let cached_plan = cached_planner.plan(scene)?;
            let fresh_plan = FramePlanner::default().plan(scene)?;
            assert_eq!(cached_plan, fresh_plan);
        }
        Ok(())
    }
}
