// SPDX-License-Identifier: GPL-3.0-only
use crate::DrawError;
use crate::blend::BlendMode;
use crate::blur::{BlurEdgeMode, BlurPyramidPlan};
use crate::color::WorkingColor;
use crate::geometry::{AffineTransform, PixelExtent, PixelRect};
use crate::primitive::{LoweringScope, PathCache, PrimitiveOp};
use crate::scalar::UnitInterval;
use crate::scene::{
    BackdropBlur, CommandKind, DrawnArea, FrameSceneRef, Group, LeafId, RetainedLeaf,
    SceneCommands, SceneItem, SceneScope,
};
use crate::shape::{ClipStack, RoundedRectShape, ShapeArena, ShapeId};
use std::ops::Range;

mod damage;

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct WorkingTargetId(usize);

impl WorkingTargetId {
    pub const ROOT: Self = Self(0);

    #[must_use]
    pub const fn slot(self) -> usize {
        self.0
    }

    const fn nested(self) -> Self {
        Self(self.0 + 1)
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct PlannedBatch {
    blend: BlendMode,
    bounds: PixelRect,
    ops: Range<usize>,
}

impl PlannedBatch {
    #[must_use]
    pub const fn blend(&self) -> BlendMode {
        self.blend
    }

    #[must_use]
    pub const fn bounds(&self) -> PixelRect {
        self.bounds
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct PlannedLeaf {
    id: LeafId,
    ops: Range<usize>,
    placement: AffineTransform,
    clip: Option<ClipStack>,
}

impl PlannedLeaf {
    #[must_use]
    pub const fn id(&self) -> LeafId {
        self.id
    }

    #[must_use]
    pub fn ops(&self) -> Range<usize> {
        self.ops.clone()
    }

    #[must_use]
    pub const fn placement(&self) -> AffineTransform {
        self.placement
    }

    #[must_use]
    pub const fn clip(&self) -> Option<ClipStack> {
        self.clip
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct GeometryPass {
    target: WorkingTargetId,
    clear: Option<WorkingColor>,
    scissor: PixelRect,
    batches: Range<usize>,
}

impl GeometryPass {
    #[must_use]
    pub const fn target(&self) -> WorkingTargetId {
        self.target
    }

    #[must_use]
    pub const fn clear(&self) -> Option<WorkingColor> {
        self.clear
    }

    #[must_use]
    pub const fn scissor(&self) -> PixelRect {
        self.scissor
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct BackdropBlurPass {
    target: WorkingTargetId,
    region: ShapeId,
    plan: BlurPyramidPlan,
    tint: Option<WorkingColor>,
    clip: Option<ClipStack>,
    written: PixelRect,
}

impl BackdropBlurPass {
    #[must_use]
    pub const fn target(&self) -> WorkingTargetId {
        self.target
    }

    #[must_use]
    pub const fn region(&self) -> ShapeId {
        self.region
    }

    #[must_use]
    pub const fn plan(&self) -> BlurPyramidPlan {
        self.plan
    }

    #[must_use]
    pub const fn tint(&self) -> Option<WorkingColor> {
        self.tint
    }

    #[must_use]
    pub const fn clip(&self) -> Option<ClipStack> {
        self.clip
    }

    #[must_use]
    pub const fn written(&self) -> PixelRect {
        self.written
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct CompositePass {
    source: WorkingTargetId,
    destination: WorkingTargetId,
    opacity: UnitInterval,
    blend: BlendMode,
    blur: Option<BlurPyramidPlan>,
    clip: Option<ClipStack>,
    bounds: PixelRect,
}

impl CompositePass {
    #[must_use]
    pub const fn source(&self) -> WorkingTargetId {
        self.source
    }

    #[must_use]
    pub const fn destination(&self) -> WorkingTargetId {
        self.destination
    }

    #[must_use]
    pub const fn opacity(&self) -> UnitInterval {
        self.opacity
    }

    #[must_use]
    pub const fn blend(&self) -> BlendMode {
        self.blend
    }

    #[must_use]
    pub const fn blur(&self) -> Option<BlurPyramidPlan> {
        self.blur
    }

    #[must_use]
    pub const fn clip(&self) -> Option<ClipStack> {
        self.clip
    }

    #[must_use]
    pub const fn bounds(&self) -> PixelRect {
        self.bounds
    }
}

#[derive(Clone, Debug, PartialEq)]
pub enum PassKind {
    Geometry(GeometryPass),
    BackdropBlur(BackdropBlurPass),
    CompositeTarget(CompositePass),
}

impl PassKind {
    const fn deepest_target(&self) -> WorkingTargetId {
        match self {
            Self::Geometry(pass) => pass.target,
            Self::BackdropBlur(pass) => pass.target,
            Self::CompositeTarget(pass) => pass.source,
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct PlannerMetrics {
    pub pass_count: usize,
    pub batch_count: usize,
    pub primitive_count: usize,
    pub culled_count: usize,
    pub folded_groups: usize,
    pub offscreen_targets: usize,
}

#[derive(Clone, Debug, PartialEq)]
pub struct ExecutionPlan {
    extent: PixelExtent,
    scissor: Option<PixelRect>,
    passes: Vec<PassKind>,
    batches: Vec<PlannedBatch>,
    ops: Vec<PrimitiveOp>,
    leaves: Vec<PlannedLeaf>,
    shapes: ShapeArena,
    culled_count: usize,
    folded_groups: usize,
}

impl ExecutionPlan {
    #[must_use]
    pub fn empty(extent: PixelExtent) -> Self {
        Self {
            extent,
            scissor: None,
            passes: Vec::new(),
            batches: Vec::new(),
            ops: Vec::new(),
            leaves: Vec::new(),
            shapes: ShapeArena::default(),
            culled_count: 0,
            folded_groups: 0,
        }
    }

    fn clear(&mut self, extent: PixelExtent) {
        self.extent = extent;
        self.scissor = None;
        self.passes.clear();
        self.batches.clear();
        self.ops.clear();
        self.leaves.clear();
        self.shapes.clear();
        self.culled_count = 0;
        self.folded_groups = 0;
    }

    #[must_use]
    pub const fn extent(&self) -> PixelExtent {
        self.extent
    }

    #[must_use]
    pub const fn scissor(&self) -> Option<PixelRect> {
        self.scissor
    }

    #[must_use]
    pub fn passes(&self) -> &[PassKind] {
        &self.passes
    }

    #[must_use]
    pub fn batches_of(&self, pass: &GeometryPass) -> &[PlannedBatch] {
        &self.batches[pass.batches.clone()]
    }

    #[must_use]
    pub fn ops_of(&self, batch: &PlannedBatch) -> &[PrimitiveOp] {
        &self.ops[batch.ops.clone()]
    }

    #[must_use]
    pub fn ops(&self) -> &[PrimitiveOp] {
        &self.ops
    }

    #[must_use]
    pub fn leaves(&self) -> &[PlannedLeaf] {
        &self.leaves
    }

    #[must_use]
    pub const fn shapes(&self) -> &ShapeArena {
        &self.shapes
    }

    #[must_use]
    pub fn offscreen_target_count(&self) -> usize {
        (self.passes.iter())
            .map(|pass| pass.deepest_target().slot())
            .max()
            .unwrap_or(0)
    }

    pub fn check_target_extent(&self, target: PixelExtent) -> Result<(), DrawError> {
        self.extent.require_target(target)
    }

    #[must_use]
    pub fn metrics(&self) -> PlannerMetrics {
        PlannerMetrics {
            pass_count: self.passes.len(),
            batch_count: self.batches.len(),
            primitive_count: self.ops.len(),
            culled_count: self.culled_count,
            folded_groups: self.folded_groups,
            offscreen_targets: self.offscreen_target_count(),
        }
    }
}

#[derive(Debug, Default)]
pub struct FramePlanner {
    lowered_children: Vec<PrimitiveOp>,
    child_pixels: Vec<PixelRect>,
    paths: PathCache,
}

impl FramePlanner {
    pub fn plan(&mut self, scene: FrameSceneRef<'_>) -> Result<ExecutionPlan, DrawError> {
        let mut plan = ExecutionPlan::empty(scene.extent());
        self.plan_into(scene, &mut plan)?;
        Ok(plan)
    }

    pub fn plan_into(
        &mut self,
        scene: FrameSceneRef<'_>,
        out: &mut ExecutionPlan,
    ) -> Result<(), DrawError> {
        out.clear(scene.extent());
        let planned = self.fill(scene, out);
        if planned.is_err() {
            out.clear(scene.extent());
        }
        self.paths.forget_unused();
        planned
    }

    fn fill(
        &mut self,
        scene: FrameSceneRef<'_>,
        plan: &mut ExecutionPlan,
    ) -> Result<(), DrawError> {
        let Some(requested) = scene.scissor() else {
            return Ok(());
        };
        let commands = scene.commands();
        let damage = damage::damage_closed_under_blurs(commands, requested, scene.extent())?;
        plan.scissor = Some(damage);
        let mut planning = Planning {
            plan,
            lowered_children: &mut self.lowered_children,
            child_pixels: &mut self.child_pixels,
            paths: &mut self.paths,
        };
        let mut root = OpenPass {
            target: WorkingTargetId::ROOT,
            damage,
            scissor: damage,
            clear: Some(scene.clear_color()),
            first_batch: 0,
            first_pass: 0,
        };
        planning.emit(commands, LoweringScope::ROOT, &mut root)?;
        planning.close(&mut root)
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum GroupChildren {
    LoweredPrimitives,
    RecordedCommands,
}

struct OpenPass {
    target: WorkingTargetId,
    damage: PixelRect,
    scissor: PixelRect,
    clear: Option<WorkingColor>,
    first_batch: usize,
    first_pass: usize,
}

impl OpenPass {
    fn visible_within(&self, clip: Option<ClipStack>) -> Option<PixelRect> {
        match clip {
            Some(clip) => clip.bounds().intersect(self.scissor),
            None => Some(self.scissor),
        }
    }
}

struct Planning<'run> {
    plan: &'run mut ExecutionPlan,
    lowered_children: &'run mut Vec<PrimitiveOp>,
    child_pixels: &'run mut Vec<PixelRect>,
    paths: &'run mut PathCache,
}

impl Planning<'_> {
    fn target_scissor(
        &self,
        written: PixelRect,
        read_reach: f64,
        commands: SceneCommands<'_>,
    ) -> Result<PixelRect, DrawError> {
        let backdrop_reach = commands.reach_of_backdrops_in_same_target(self.plan.extent)?;
        written.grown_within(read_reach + backdrop_reach, self.plan.extent)
    }

    fn emit(
        &mut self,
        commands: SceneCommands<'_>,
        scope: LoweringScope,
        pass: &mut OpenPass,
    ) -> Result<(), DrawError> {
        commands
            .items()
            .try_for_each(|item| self.emit_item(item, scope, pass))
    }

    fn emit_item(
        &mut self,
        item: SceneItem<'_>,
        scope: LoweringScope,
        pass: &mut OpenPass,
    ) -> Result<(), DrawError> {
        match item {
            SceneItem::Primitive(primitive) => {
                if let Some(op) =
                    PrimitiveOp::lower(primitive, scope, &mut self.plan.shapes, self.paths)?
                {
                    self.push_op(op, pass);
                }
                Ok(())
            }
            SceneItem::BackdropBlur(blur) => self
                .emit_backdrop_blur(blur, scope, pass)
                .map_err(DrawError::lowering(CommandKind::BackdropBlur)),
            SceneItem::Scoped {
                scope: SceneScope::Clip(clip),
                commands,
            } => {
                let shape = RoundedRectShape::new(*clip, scope.transform)
                    .map_err(DrawError::lowering(CommandKind::Clip))?;
                if let Some(clip) = self.plan.shapes.clip_within(scope.clip, shape) {
                    self.emit(
                        commands,
                        LoweringScope {
                            clip: Some(clip),
                            ..scope
                        },
                        pass,
                    )
                } else {
                    self.plan.culled_count += 1;
                    Ok(())
                }
            }
            SceneItem::Scoped {
                scope: SceneScope::Transform(inner),
                commands,
            } => {
                let transform = (scope.transform.concat(*inner))
                    .map_err(DrawError::lowering(CommandKind::Transform))?;
                self.emit(commands, LoweringScope { transform, ..scope }, pass)
            }
            SceneItem::Scoped {
                scope: SceneScope::Group(group),
                commands,
            } => self.emit_group(*group, commands, scope, pass),
            SceneItem::Retained(leaf) => self.emit_retained(leaf, scope, pass),
        }
    }

    fn emit_retained(
        &mut self,
        leaf: &RetainedLeaf,
        scope: LoweringScope,
        pass: &mut OpenPass,
    ) -> Result<(), DrawError> {
        let area = leaf.drawn_area().placed(scope.transform)?;
        if pass
            .visible_within(scope.clip)
            .is_some_and(|visible| area.meets(visible))
        {
            let first = self.plan.ops.len();
            self.emit(leaf.commands(), scope, pass)?;
            self.plan.leaves.push(PlannedLeaf {
                id: leaf.id(),
                ops: first..self.plan.ops.len(),
                placement: scope.transform,
                clip: scope.clip,
            });
            Ok(())
        } else {
            self.plan.culled_count += 1;
            Ok(())
        }
    }

    fn emit_backdrop_blur(
        &mut self,
        blur: &BackdropBlur,
        scope: LoweringScope,
        pass: &mut OpenPass,
    ) -> Result<(), DrawError> {
        let region = RoundedRectShape::new(blur.region, scope.transform)?;
        let Some(written) = (pass.visible_within(scope.clip))
            .and_then(|visible| region.bounds().intersect(visible))
        else {
            self.plan.culled_count += 1;
            return Ok(());
        };
        let plan = BlurPyramidPlan::plan(blur.sigma, blur.edge_mode, self.plan.extent)?;
        self.flush(pass);
        let region = self.plan.shapes.push(region);
        self.plan
            .passes
            .push(PassKind::BackdropBlur(BackdropBlurPass {
                target: pass.target,
                region,
                plan,
                tint: blur.tint,
                clip: scope.clip,
                written: written.covered_pixels(),
            }));
        Ok(())
    }

    fn emit_group(
        &mut self,
        group: Group,
        children: SceneCommands<'_>,
        scope: LoweringScope,
        pass: &mut OpenPass,
    ) -> Result<(), DrawError> {
        let visible = pass.visible_within(scope.clip);
        let written = match group.drawn_area(children, scope.transform)? {
            DrawnArea::Nothing => None,
            DrawnArea::Within(area) => visible.and_then(|visible| area.intersect(visible)),
            DrawnArea::Everywhere => visible,
        };
        let Some(written) = written.map(PixelRect::covered_pixels) else {
            self.plan.culled_count += 1;
            return Ok(());
        };
        let form = self.lower_children_of_foldable_group(group, children, scope)?;
        if form == GroupChildren::LoweredPrimitives && self.lowered_children_fold_exactly() {
            self.plan.folded_groups += 1;
            self.push_lowered_children(pass, |op| op.folded_into_group(group.opacity));
            return Ok(());
        }
        self.flush(pass);
        let blur = (group.blur)
            .map(|sigma| BlurPyramidPlan::plan(sigma, BlurEdgeMode::Decal, self.plan.extent))
            .transpose()
            .map_err(DrawError::lowering(CommandKind::Group))?;
        let read_reach = blur.map_or(0.0, BlurPyramidPlan::reach);
        let mut offscreen = OpenPass {
            target: pass.target.nested(),
            damage: written.grown_within(read_reach, self.plan.extent)?,
            scissor: self.target_scissor(written, read_reach, children)?,
            clear: Some(WorkingColor::TRANSPARENT),
            first_batch: self.plan.batches.len(),
            first_pass: self.plan.passes.len(),
        };
        if form == GroupChildren::LoweredPrimitives {
            self.push_lowered_children(&offscreen, |op| op);
        } else {
            self.emit(
                children,
                LoweringScope {
                    clip: None,
                    ..scope
                },
                &mut offscreen,
            )?;
        }
        self.close(&mut offscreen)?;
        pass.first_batch = offscreen.first_batch;
        self.plan
            .passes
            .push(PassKind::CompositeTarget(CompositePass {
                source: offscreen.target,
                destination: pass.target,
                opacity: group.opacity,
                blend: group.blend,
                blur,
                clip: scope.clip,
                bounds: written,
            }));
        Ok(())
    }

    fn lower_children_of_foldable_group(
        &mut self,
        group: Group,
        children: SceneCommands<'_>,
        scope: LoweringScope,
    ) -> Result<GroupChildren, DrawError> {
        self.lowered_children.clear();
        let foldable = group.blend == BlendMode::SrcOver
            && group.blur.is_none()
            && scope.clip.is_none()
            && children
                .items()
                .all(|item| matches!(item, SceneItem::Primitive(_)));
        if !foldable {
            return Ok(GroupChildren::RecordedCommands);
        }
        for item in children.items() {
            if let SceneItem::Primitive(primitive) = item
                && let Some(op) =
                    PrimitiveOp::lower(primitive, scope, &mut self.plan.shapes, self.paths)?
            {
                self.lowered_children.push(op);
            }
        }
        Ok(GroupChildren::LoweredPrimitives)
    }

    fn lowered_children_fold_exactly(&mut self) -> bool {
        if (self.lowered_children.iter()).any(|op| op.blend() != BlendMode::SrcOver) {
            return false;
        }
        self.child_pixels.clear();
        (self.child_pixels).extend(
            self.lowered_children
                .iter()
                .map(|op| op.bounds().covered_pixels()),
        );
        self.child_pixels
            .sort_by(|a, b| a.min_x().total_cmp(&b.min_x()));
        let pixels = &self.child_pixels;
        pixels.iter().enumerate().all(|(index, rect)| {
            (pixels[index + 1..].iter())
                .take_while(|later| later.min_x() < rect.max_x())
                .all(|later| !later.overlaps(*rect))
        })
    }

    fn push_lowered_children(
        &mut self,
        pass: &OpenPass,
        placed: impl Fn(PrimitiveOp) -> PrimitiveOp,
    ) {
        let mut lowered = std::mem::take(self.lowered_children);
        for op in lowered.drain(..) {
            self.push_op(placed(op), pass);
        }
        *self.lowered_children = lowered;
    }

    fn push_op(&mut self, op: PrimitiveOp, pass: &OpenPass) {
        let Some(bounds) = (op.visible_bounds()).and_then(|bounds| bounds.intersect(pass.scissor))
        else {
            self.plan.culled_count += 1;
            return;
        };
        let blend = op.blend();
        self.plan.ops.push(op);
        let end = self.plan.ops.len();
        let batches_in_pass = self.plan.batches.len() - pass.first_batch;
        match self.plan.batches.last_mut() {
            Some(last)
                if batches_in_pass > 0
                    && last.blend == blend
                    && (blend.coverage_folds_into_source()
                        || !last.bounds.shares_a_pixel_with(bounds)) =>
            {
                last.bounds = last.bounds.union(bounds);
                last.ops.end = end;
            }
            _ => self.plan.batches.push(PlannedBatch {
                blend,
                bounds,
                ops: end - 1..end,
            }),
        }
    }

    fn close(&mut self, pass: &mut OpenPass) -> Result<(), DrawError> {
        self.flush(pass);
        let mut later_reach = 0.0;
        for at in (pass.first_pass..self.plan.passes.len()).rev() {
            let PassKind::BackdropBlur(backdrop) = &mut self.plan.passes[at] else {
                continue;
            };
            if backdrop.target != pass.target {
                continue;
            }
            let needed = pass.damage.grown_within(later_reach, self.plan.extent)?;
            later_reach += backdrop.plan.reach();
            if let Some(written) = backdrop.written.intersect(needed) {
                backdrop.written = written.covered_pixels();
            } else {
                let _outside_every_needed_pixel = self.plan.passes.remove(at);
                self.plan.culled_count += 1;
            }
        }
        Ok(())
    }

    fn flush(&mut self, pass: &mut OpenPass) {
        let batches = pass.first_batch..self.plan.batches.len();
        if batches.is_empty() && pass.clear.is_none() {
            return;
        }
        pass.first_batch = batches.end;
        self.plan.passes.push(PassKind::Geometry(GeometryPass {
            target: pass.target,
            clear: pass.clear.take(),
            scissor: pass.scissor,
            batches,
        }));
    }
}

#[cfg(test)]
mod tests;
