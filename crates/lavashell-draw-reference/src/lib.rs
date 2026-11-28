// SPDX-License-Identifier: GPL-3.0-only
#![forbid(unsafe_code)]

pub mod register;

mod painter;

#[cfg(test)]
mod tests;

use lavashell_draw::{
    BlurEdgeMode, BlurPyramidPlan, CanvasBackend, CompletedFrame, DrawError, ExecutionPlan,
    FrameMetrics, FrameSceneRef, HostTarget, LoweringScope, PassKind, PathCache, PixelExtent,
    PixelRect, PrimitiveOp, ReadbackRequest, RoundedRectShape, SceneCommands, SceneItem,
    SceneScope, ShapeArena, WorkingImage, WorkingTargetId,
};
use lavashell_store::SurfaceKey;
use painter::{Backdrop, GroupComposite, Painter};
use std::time::Instant;

pub const REFERENCE_BACKEND_NAME: &str = "reference-cpu";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ReferencePrecision {
    ExactF64,
    WorkingRgba16F,
}

#[derive(Debug)]
pub struct ReferenceBackend {
    painter: Painter,
    targets: Vec<WorkingImage>,
}

struct FrameCounts {
    passes: usize,
    draw_calls: usize,
}

impl ReferenceBackend {
    #[must_use]
    pub const fn new(precision: ReferencePrecision) -> Self {
        Self {
            painter: Painter { precision },
            targets: Vec::new(),
        }
    }

    #[must_use]
    pub fn root_image(&self) -> Option<&WorkingImage> {
        self.targets.first()
    }

    pub fn evaluate_direct_oracle(
        &mut self,
        target: &mut HostTarget,
        scene: FrameSceneRef<'_>,
        readback: ReadbackRequest,
    ) -> Result<CompletedFrame, DrawError> {
        let start = Instant::now();
        let extent = check_extent(scene.extent(), target)?;
        self.prepare_targets(extent, 1);
        let root = &mut self.targets[0];
        let full = PixelRect::from_extent(extent);
        self.painter.fill(root, full, scene.clear_color())?;
        let mut walk = DirectWalk {
            painter: self.painter,
            extent,
            shapes: ShapeArena::default(),
            paths: PathCache::default(),
            counts: FrameCounts {
                passes: 1,
                draw_calls: 0,
            },
        };
        walk.draw(scene.commands(), LoweringScope::ROOT, root)?;
        store_damage(target, root, scene.scissor())?;
        Ok(completed(start, &walk.counts, target, readback))
    }

    fn prepare_targets(&mut self, extent: PixelExtent, count: usize) {
        for image in &mut self.targets {
            if image.extent() != extent {
                image.reset(extent);
            }
        }
        while self.targets.len() < count {
            self.targets.push(WorkingImage::transparent(extent));
        }
    }

    fn execute_pass(&mut self, pass: &PassKind, plan: &ExecutionPlan) -> Result<(), DrawError> {
        let shapes = plan.shapes();
        match pass {
            PassKind::Geometry(geometry) => {
                let image = &mut self.targets[depth(geometry.target())];
                if let Some(clear) = geometry.clear() {
                    self.painter.fill(image, geometry.scissor(), clear)?;
                }
                for batch in plan.batches_of(geometry) {
                    for op in plan.ops_of(batch) {
                        self.painter
                            .draw_op(image, op, shapes, geometry.scissor())?;
                    }
                }
                Ok(())
            }
            PassKind::BackdropBlur(blur) => self.painter.blur_backdrop(
                &mut self.targets[depth(blur.target())],
                Backdrop {
                    region: shapes.shape(blur.region()),
                    clip: blur.clip(),
                    plan: blur.plan(),
                    tint: blur.tint(),
                    written: blur.written(),
                },
                shapes,
            ),
            PassKind::CompositeTarget(composite) => {
                let (shallower, deeper) = self.targets.split_at_mut(depth(composite.source()));
                self.painter.composite(
                    &mut shallower[depth(composite.destination())],
                    &deeper[0],
                    GroupComposite {
                        opacity: composite.opacity(),
                        blend: composite.blend(),
                        blur: composite.blur(),
                        clip: composite.clip(),
                    },
                    shapes,
                    composite.bounds(),
                )
            }
        }
    }
}

impl CanvasBackend<HostTarget> for ReferenceBackend {
    fn name(&self) -> &'static str {
        REFERENCE_BACKEND_NAME
    }

    fn execute_plan(
        &mut self,
        target: &mut HostTarget,
        plan: &ExecutionPlan,
        readback: ReadbackRequest,
    ) -> Result<CompletedFrame, DrawError> {
        let start = Instant::now();
        let extent = check_extent(plan.extent(), target)?;
        self.prepare_targets(extent, plan.metrics().offscreen_targets as usize + 1);
        let mut counts = FrameCounts {
            passes: plan.passes().len(),
            draw_calls: 0,
        };
        for pass in plan.passes() {
            counts.draw_calls += match pass {
                PassKind::Geometry(geometry) => plan.batches_of(geometry).len(),
                PassKind::BackdropBlur(_) | PassKind::CompositeTarget(_) => 1,
            };
            self.execute_pass(pass, plan)?;
        }
        store_damage(target, &self.targets[0], plan.scissor())?;
        Ok(completed(start, &counts, target, readback))
    }

    fn retire(&mut self, _surface_state_lives_in_the_target: SurfaceKey) {}
}

struct DirectWalk {
    painter: Painter,
    extent: PixelExtent,
    shapes: ShapeArena,
    paths: PathCache,
    counts: FrameCounts,
}

impl DirectWalk {
    fn draw(
        &mut self,
        commands: SceneCommands<'_>,
        scope: LoweringScope,
        image: &mut WorkingImage,
    ) -> Result<(), DrawError> {
        let full = PixelRect::from_extent(self.extent);
        for item in commands.items() {
            match item {
                SceneItem::Primitive(primitive) => {
                    if let Some(op) =
                        PrimitiveOp::lower(primitive, scope, &mut self.shapes, &mut self.paths)?
                    {
                        self.counts.draw_calls += 1;
                        self.painter.draw_op(image, &op, &self.shapes, full)?;
                    }
                }
                SceneItem::BackdropBlur(blur) => {
                    self.counts.draw_calls += 1;
                    let region = RoundedRectShape::new(blur.region, scope.transform)?;
                    let backdrop = Backdrop {
                        region: &region,
                        clip: scope.clip,
                        plan: BlurPyramidPlan::plan(blur.sigma, blur.edge_mode, self.extent)?,
                        tint: blur.tint,
                        written: region.bounds().covered_pixels(),
                    };
                    self.painter.blur_backdrop(image, backdrop, &self.shapes)?;
                }
                SceneItem::Scoped {
                    scope: SceneScope::Clip(clip),
                    commands,
                } => {
                    let shape = RoundedRectShape::new(*clip, scope.transform)?;
                    if let Some(clip) = self.shapes.clip_within(scope.clip, shape) {
                        self.draw(
                            commands,
                            LoweringScope {
                                clip: Some(clip),
                                ..scope
                            },
                            image,
                        )?;
                    }
                }
                SceneItem::Scoped {
                    scope: SceneScope::Transform(inner),
                    commands,
                } => {
                    let transform = scope.transform.concat(*inner)?;
                    self.draw(commands, LoweringScope { transform, ..scope }, image)?;
                }
                SceneItem::Scoped {
                    scope: SceneScope::Group(group),
                    commands,
                } => {
                    let mut layer = WorkingImage::transparent(self.extent);
                    self.draw(
                        commands,
                        LoweringScope {
                            clip: None,
                            ..scope
                        },
                        &mut layer,
                    )?;
                    self.counts.draw_calls += 1;
                    let blur = (group.blur)
                        .map(|sigma| BlurPyramidPlan::plan(sigma, BlurEdgeMode::Decal, self.extent))
                        .transpose()?;
                    let composite = GroupComposite {
                        opacity: group.opacity,
                        blend: group.blend,
                        blur,
                        clip: scope.clip,
                    };
                    self.painter
                        .composite(image, &layer, composite, &self.shapes, full)?;
                }
                SceneItem::Retained(leaf) => self.draw(leaf.commands(), scope, image)?,
            }
        }
        Ok(())
    }
}

fn depth(target: WorkingTargetId) -> usize {
    target.nesting_depth() as usize
}

fn check_extent(planned: PixelExtent, target: &HostTarget) -> Result<PixelExtent, DrawError> {
    if planned == target.extent() {
        Ok(planned)
    } else {
        Err(DrawError::TargetExtentMismatch {
            plan: planned,
            target: target.extent(),
        })
    }
}

fn store_damage(
    target: &mut HostTarget,
    root: &WorkingImage,
    damage: Option<PixelRect>,
) -> Result<(), DrawError> {
    match damage.and_then(|damage| damage.pixel_range(target.extent())) {
        Some(region) => target.store_region(root, &region),
        None => Ok(()),
    }
}

fn completed(
    start: Instant,
    counts: &FrameCounts,
    target: &HostTarget,
    readback: ReadbackRequest,
) -> CompletedFrame {
    CompletedFrame {
        metrics: FrameMetrics {
            pass_count: counts.passes,
            draw_calls: counts.draw_calls,
            uploaded_bytes: 0,
            cpu_time: start.elapsed(),
            submission: None,
        },
        readback: target.readback(readback),
    }
}
