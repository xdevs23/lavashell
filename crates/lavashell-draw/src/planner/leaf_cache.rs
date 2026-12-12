// SPDX-License-Identifier: GPL-3.0-only
use super::{ExecutionPlan, LoweringIdentity, OpenPass};
use crate::DrawError;
use crate::blend::BlendMode;
use crate::geometry::AffineTransform;
use crate::paint::Paint;
use crate::path::FillRule;
use crate::placement::Placement;
use crate::primitive::{
    LoweringScope, PathCache, PrimitiveOp, UniformLocalPath, UniformPathStep,
    normalized_matrix_bits, similarity_canonical_scale,
};
use crate::scene::{
    CommandKind, LeafId, PrimitiveCommand, RetainedLeaf, SceneCommands, SceneItem, SceneScope,
};
use crate::shape::{LocalShapeArena, ShapeArena};
use std::collections::HashMap;
use std::collections::hash_map::Entry;

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
struct LoweredLeafKey {
    id: LeafId,
    transform: [u64; 6],
    blend: BlendMode,
}

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
struct SimilarityLeafKey {
    id: LeafId,
    scale: u64,
    blend: BlendMode,
}

#[derive(Debug)]
struct CachedSimilarityPath {
    inner_transforms: Box<[AffineTransform]>,
    local: UniformLocalPath,
    rule: FillRule,
    paint: Paint,
    kind: CommandKind,
}

enum SimilarityReuse {
    Reused(Option<LoweringIdentity>),
    Fallback,
}

impl CachedSimilarityPath {
    fn push_lowered(
        &self,
        leaf_transform: AffineTransform,
        ops: &mut Vec<PrimitiveOp>,
    ) -> Result<UniformPathStep, DrawError> {
        let mut transform = leaf_transform;
        for &inner in &self.inner_transforms {
            transform = transform
                .concat(inner)
                .map_err(DrawError::lowering(CommandKind::Transform))?;
        }
        self.local
            .push_lowered(transform, self.rule, &self.paint, Placement::ROOT, ops)
            .map_err(DrawError::lowering(self.kind))
    }
}

#[derive(Debug)]
enum SimilarityLeafState {
    Eligible {
        paths: Vec<CachedSimilarityPath>,
        last_transform: [u64; 6],
        last_ops: Vec<PrimitiveOp>,
        last_lowering: LoweringIdentity,
    },
    Ineligible,
}

#[derive(Debug)]
struct CachedSimilarityLeaf {
    state: SimilarityLeafState,
    used: bool,
}

#[derive(Debug)]
pub(super) struct CachedLoweredLeaf {
    lowering: LoweringIdentity,
    ops: Vec<PrimitiveOp>,
    shapes: LocalShapeArena,
    culled_count: usize,
    used: bool,
}

#[derive(Debug, Default)]
pub(super) struct LeafLoweringCache {
    entries: HashMap<LoweredLeafKey, CachedLoweredLeaf>,
    similarity: HashMap<SimilarityLeafKey, CachedSimilarityLeaf>,
}

impl LeafLoweringCache {
    pub(super) fn emit_cached(
        &mut self,
        leaf: &RetainedLeaf,
        inside: LoweringScope,
        paths: &mut PathCache,
        plan: &mut ExecutionPlan,
        pass: &OpenPass,
    ) -> Result<Option<LoweringIdentity>, DrawError> {
        let placement = inside.placement();
        let exact_key = LoweredLeafKey {
            id: leaf.id().clone(),
            transform: normalized_matrix_bits(inside.transform),
            blend: inside.blend,
        };
        if let Some(cached) = self.entries.get_mut(&exact_key) {
            cached.used = true;
            return Ok(emit_lowered_leaf(cached, placement, plan, pass));
        }
        if !inside.transform.is_axis_aligned()
            && is_similarity_path_leaf(leaf.commands())
            && let Some(scale) = similarity_canonical_scale(inside.transform)
            && let SimilarityReuse::Reused(lowering) =
                self.try_emit_similarity(leaf, inside, scale, paths, plan, pass)?
        {
            return Ok(lowering);
        }
        let cached = self.lower_exact(exact_key, leaf, inside.transform, inside.blend, paths)?;
        Ok(emit_lowered_leaf(cached, placement, plan, pass))
    }

    fn try_emit_similarity(
        &mut self,
        leaf: &RetainedLeaf,
        inside: LoweringScope,
        scale: u64,
        paths: &mut PathCache,
        plan: &mut ExecutionPlan,
        pass: &OpenPass,
    ) -> Result<SimilarityReuse, DrawError> {
        let key = SimilarityLeafKey {
            id: leaf.id().clone(),
            scale,
            blend: inside.blend,
        };
        let transform_bits = normalized_matrix_bits(inside.transform);
        let placement = inside.placement();
        if let Some(entry) = self.similarity.get_mut(&key) {
            entry.used = true;
            let SimilarityLeafState::Eligible {
                paths: cached_paths,
                last_transform,
                last_ops,
                last_lowering,
            } = &mut entry.state
            else {
                return Ok(SimilarityReuse::Fallback);
            };
            if *last_transform != transform_bits {
                let Some(ops) = lower_similarity_paths(cached_paths, inside.transform)? else {
                    return Ok(SimilarityReuse::Fallback);
                };
                *last_transform = transform_bits;
                *last_ops = ops;
                *last_lowering = LoweringIdentity::new();
            }
            return Ok(SimilarityReuse::Reused(emit_ops_with_lowering(
                last_ops,
                0,
                0,
                placement,
                last_lowering,
                plan,
                pass,
            )));
        }
        let state = build_similarity_leaf(leaf.commands(), inside.transform, paths)?;
        let reuse = match &state {
            SimilarityLeafState::Eligible {
                last_ops,
                last_lowering,
                ..
            } => SimilarityReuse::Reused(emit_ops_with_lowering(
                last_ops,
                0,
                0,
                placement,
                last_lowering,
                plan,
                pass,
            )),
            SimilarityLeafState::Ineligible => SimilarityReuse::Fallback,
        };
        self.similarity
            .extend([(key, CachedSimilarityLeaf { state, used: true })]);
        Ok(reuse)
    }

    fn lower_exact(
        &mut self,
        key: LoweredLeafKey,
        leaf: &RetainedLeaf,
        transform: AffineTransform,
        blend: BlendMode,
        paths: &mut PathCache,
    ) -> Result<&CachedLoweredLeaf, DrawError> {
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
                    lowering: LoweringIdentity::new(),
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
            .retain(|_key, cached| std::mem::take(&mut cached.used));
        self.similarity
            .retain(|_key, cached| std::mem::take(&mut cached.used));
    }
}

fn emit_ops_with_lowering(
    ops: &[PrimitiveOp],
    shape_base: usize,
    outline_base: usize,
    placement: Placement,
    lowering: &LoweringIdentity,
    plan: &mut ExecutionPlan,
    pass: &OpenPass,
) -> Option<LoweringIdentity> {
    let ops_before = plan.ops.len();
    for op in ops {
        plan.push_op(op.rebased(shape_base, outline_base, placement), pass);
    }
    (plan.ops.len() - ops_before == ops.len()).then(|| lowering.clone())
}

fn emit_lowered_leaf(
    cached: &CachedLoweredLeaf,
    placement: Placement,
    plan: &mut ExecutionPlan,
    pass: &OpenPass,
) -> Option<LoweringIdentity> {
    let (shape_base, outline_base) = plan.shapes.append(&cached.shapes);
    plan.culled_count += cached.culled_count;
    emit_ops_with_lowering(
        &cached.ops,
        shape_base,
        outline_base,
        placement,
        &cached.lowering,
        plan,
        pass,
    )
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

fn is_similarity_path_leaf(commands: SceneCommands<'_>) -> bool {
    commands.items().all(|item| match item {
        SceneItem::Primitive(
            PrimitiveCommand::FillPath { .. } | PrimitiveCommand::StrokePath { .. },
        ) => true,
        SceneItem::Scoped {
            scope: SceneScope::Transform(_),
            commands,
        } => is_similarity_path_leaf(commands),
        SceneItem::Primitive(_)
        | SceneItem::Scoped { .. }
        | SceneItem::BackdropBlur(_)
        | SceneItem::Retained(_) => false,
    })
}

fn lower_similarity_paths(
    paths: &[CachedSimilarityPath],
    leaf_transform: AffineTransform,
) -> Result<Option<Vec<PrimitiveOp>>, DrawError> {
    let mut ops = Vec::with_capacity(paths.len());
    for item in paths {
        match item.push_lowered(leaf_transform, &mut ops)? {
            UniformPathStep::Lowered => {}
            UniformPathStep::Incompatible => return Ok(None),
        }
    }
    Ok(Some(ops))
}

fn build_similarity_leaf(
    commands: SceneCommands<'_>,
    leaf_transform: AffineTransform,
    paths: &mut PathCache,
) -> Result<SimilarityLeafState, DrawError> {
    let mut collected = Vec::new();
    let mut ops = Vec::new();
    let mut transform_stack = Vec::new();
    match collect_similarity_paths(
        commands,
        leaf_transform,
        &mut transform_stack,
        paths,
        &mut collected,
        &mut ops,
    )? {
        UniformPathStep::Lowered => Ok(SimilarityLeafState::Eligible {
            paths: collected,
            last_transform: normalized_matrix_bits(leaf_transform),
            last_ops: ops,
            last_lowering: LoweringIdentity::new(),
        }),
        UniformPathStep::Incompatible => Ok(SimilarityLeafState::Ineligible),
    }
}

fn collect_similarity_paths(
    commands: SceneCommands<'_>,
    current_transform: AffineTransform,
    transform_stack: &mut Vec<AffineTransform>,
    paths: &mut PathCache,
    collected: &mut Vec<CachedSimilarityPath>,
    ops: &mut Vec<PrimitiveOp>,
) -> Result<UniformPathStep, DrawError> {
    for item in commands.items() {
        match item {
            SceneItem::Primitive(primitive) => {
                let (path, stroke, rule, paint, kind) = match primitive {
                    PrimitiveCommand::FillPath { path, rule, paint } => {
                        (path, None, *rule, paint, CommandKind::FillPath)
                    }
                    PrimitiveCommand::StrokePath {
                        path,
                        stroke,
                        paint,
                    } => (
                        path,
                        Some(*stroke),
                        FillRule::NonZero,
                        paint,
                        CommandKind::StrokePath,
                    ),
                    PrimitiveCommand::FillRoundedRect { .. }
                    | PrimitiveCommand::FillBand { .. }
                    | PrimitiveCommand::FillField { .. }
                    | PrimitiveCommand::RoundedShadow(_)
                    | PrimitiveCommand::DrawImage(_)
                    | PrimitiveCommand::DrawGlyphs { .. }
                    | PrimitiveCommand::RunProgram { .. } => {
                        return Ok(UniformPathStep::Incompatible);
                    }
                };
                let Some(local) = paths
                    .uniform_local_path(path, stroke, current_transform)
                    .map_err(DrawError::lowering(kind))?
                else {
                    return Ok(UniformPathStep::Incompatible);
                };
                match local
                    .push_lowered(current_transform, rule, paint, Placement::ROOT, ops)
                    .map_err(DrawError::lowering(kind))?
                {
                    UniformPathStep::Lowered => {}
                    UniformPathStep::Incompatible => {
                        return Ok(UniformPathStep::Incompatible);
                    }
                }
                collected.push(CachedSimilarityPath {
                    inner_transforms: transform_stack.as_slice().into(),
                    local,
                    rule,
                    paint: paint.clone(),
                    kind,
                });
            }
            SceneItem::Scoped {
                scope: SceneScope::Transform(nested),
                commands,
            } => {
                let next_transform = current_transform
                    .concat(*nested)
                    .map_err(DrawError::lowering(CommandKind::Transform))?;
                transform_stack.push(*nested);
                let step = collect_similarity_paths(
                    commands,
                    next_transform,
                    transform_stack,
                    paths,
                    collected,
                    ops,
                )?;
                transform_stack.truncate(transform_stack.len() - 1);
                if matches!(step, UniformPathStep::Incompatible) {
                    return Ok(UniformPathStep::Incompatible);
                }
            }
            SceneItem::Scoped { .. } | SceneItem::BackdropBlur(_) | SceneItem::Retained(_) => {
                return Ok(UniformPathStep::Incompatible);
            }
        }
    }
    Ok(UniformPathStep::Lowered)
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
mod tests;
