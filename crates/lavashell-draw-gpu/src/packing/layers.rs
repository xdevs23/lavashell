// SPDX-License-Identifier: GPL-3.0-only
use super::needs::PieceNeeds;
use super::outlines::ClipRegion;
use super::{Packing, local_edges, premultiplied_in, range_edges};
use crate::error::{CountedValue, GpuDrawError};
use crate::frame_inputs::ExternalSamplingKey;
use crate::pixel_ranges::{covers_no_pixels, overlap};
use crate::scratch_size::plan_blur_batch;
use crate::steps::{
    BackdropBatch, BackdropDraw, BlurJob, DrawRun, FadeBelow, GeometryRun, Shading, Step,
};
use crate::word_space::narrow_to_f32;
use crate::workload::DrawnShading;
use lavashell_draw::{
    BackdropBlurPass, BlendMode, BlurPyramidPlan, CompositePass, GroupLayer, OpenedGroup,
    PixelRange, PixelRect, Placement, TimingLabel, UnitInterval,
};
use lavashell_draw_shaders::records::InstanceRecord;
use lavashell_draw_shaders::shader_codes::{BrushKind, LayerTint, ShaderCode, ShapeKind};
use lavashell_draw_shaders::{BlendRoute, Brushing, Coverage};

pub(super) enum BackdropFold<Sampling> {
    Folded,
    Separate(Vec<GeometryRun<Sampling>>),
}

impl<Sampling: ExternalSamplingKey> Packing<'_, Sampling> {
    pub(super) fn backdrop(
        &mut self,
        backdrop: &BackdropBlurPass,
        timed: &[TimingLabel],
    ) -> Result<(), GpuDrawError> {
        let Some(written) = backdrop.written().pixel_range(self.extent) else {
            return Ok(());
        };
        let region = self.outline(backdrop.region())?;
        let local = local_edges(&written, backdrop.placement());
        let local_quad = PixelRect::from_edges(local[0], local[1], local[2], local[3])?;
        let local_region = ClipRegion::with_axis_shape(local_quad, region.axis);
        let clip = self.clip_within(backdrop.clip(), local_region)?;
        let placement = self.placement(backdrop.placement())?;
        let placement_needs = match local_region.placed_by(backdrop.placement()) {
            Some(placed) => self.clip_needs_within(backdrop.placement().clip(), placed)?,
            None => PieceNeeds::default(),
        };
        let (tint, color) = match backdrop.tint() {
            Some(tint) => (
                LayerTint::Tinted,
                premultiplied_in(tint, self.working_space)?,
            ),
            None => (LayerTint::Plain, [0.0; 4]),
        };
        let instances = self.push_instances([InstanceRecord {
            quad: narrow_to_f32(local)?,
            clip_bounds: clip.bounds,
            color,
            shape: region.filled_within(&[local_quad])?,
            clips: clip.words,
            paint: [BrushKind::Layer.code(), 0, tint.code(), 0],
            paint_x: [0.0, 0.0, 0.0, 1.0],
            paint_y: [0.0; 4],
            placement,
        }])?;
        let blur = self.blur(backdrop.plan(), &written)?;
        let fades = self.fades_read_through(backdrop.enclosing_groups(), &blur.read)?;
        let route = self.dual_source.route(BlendMode::Src, Coverage::Shared);
        let needs = region.fill_needs().and(clip.needs).and(placement_needs);
        let shading = self.routed_layer(route, needs, &written);
        let target = backdrop.target().slot();
        let draw = BackdropDraw {
            written: written.clone(),
            blur,
            run: DrawRun {
                shading,
                mode: BlendMode::Src,
                route,
                instances,
                reads: route.reads_destination().then(|| written.clone()),
                scissor: written,
                mask: None,
                image: None,
            },
        };
        if fades.is_empty() && draw.run.reads.is_none() && self.last_step_matches_timing(timed) {
            let surface = [self.extent.width(), self.extent.height()];
            if let Some(Step::Backdrop {
                target: backdrop_target,
                fades: existing_fades,
                blurs,
                following,
            }) = self.data.steps.last_mut()
                && *backdrop_target == target
                && existing_fades.is_empty()
                && following.is_empty()
                && blurs.iter().all(|earlier| {
                    earlier.run.reads.is_none()
                        && covers_no_pixels(&overlap(&earlier.written, &draw.blur.read))
                        && covers_no_pixels(&overlap(&earlier.written, &draw.written))
                })
            {
                let jobs: Vec<&BlurJob> = blurs
                    .iter()
                    .map(|earlier| &earlier.blur)
                    .chain([&draw.blur])
                    .collect();
                if plan_blur_batch(&jobs, surface).is_some() {
                    blurs.push(draw);
                    return Ok(());
                }
            }
        }
        self.data.steps.push(Step::Backdrop {
            target,
            fades,
            blurs: BackdropBatch::one(draw),
            following: Vec::new(),
        });
        Ok(())
    }

    pub(super) fn folding_backdrop_regions(
        &self,
        target: usize,
        timed: &[TimingLabel],
    ) -> Option<Vec<PixelRange>> {
        if !self.last_step_matches_timing(timed) {
            return None;
        }
        let Some(Step::Backdrop {
            target: backdrop_target,
            blurs,
            following,
            ..
        }) = self.data.steps.last()
        else {
            return None;
        };
        if blurs.count() <= 1 || !is_foldable_backdrop(*backdrop_target, blurs, following, target) {
            return None;
        }
        Some(
            blurs
                .iter()
                .map(|backdrop| backdrop.run.scissor.clone())
                .collect(),
        )
    }

    pub(super) fn try_fold_into_backdrop(
        &mut self,
        target: usize,
        timed: &[TimingLabel],
        runs: Vec<GeometryRun<Sampling>>,
    ) -> BackdropFold<Sampling> {
        if runs.is_empty() || !self.last_step_matches_timing(timed) {
            return BackdropFold::Separate(runs);
        }
        match self.data.steps.last_mut() {
            Some(Step::Backdrop {
                target: backdrop_target,
                blurs,
                following,
                ..
            }) if is_foldable_backdrop(*backdrop_target, blurs, following, target) => {
                *following = runs;
                BackdropFold::Folded
            }
            Some(Step::Geometry { .. } | Step::Backdrop { .. } | Step::Composite { .. }) | None => {
                BackdropFold::Separate(runs)
            }
        }
    }

    fn last_step_matches_timing(&self, timed: &[TimingLabel]) -> bool {
        let end = self.data.steps.len();
        let mut matched = 0_usize;
        for span in &self.data.timed_spans {
            if span.steps.end == end {
                if !timed.contains(&span.label) {
                    return false;
                }
                matched += 1;
            }
        }
        matched == timed.len()
    }

    pub(super) fn composite(&mut self, composite: &CompositePass) -> Result<(), GpuDrawError> {
        let Some(bounds) = composite.bounds().pixel_range(self.extent) else {
            return Ok(());
        };
        let group = composite.group();
        let filter = (composite.program())
            .map(|call| self.filter_run(call, &bounds))
            .transpose()?;
        let local = local_edges(&bounds, composite.placement());
        let local_quad = PixelRect::from_edges(local[0], local[1], local[2], local[3])?;
        let clip = self.clip_within(composite.clip(), ClipRegion::rect(local_quad))?;
        let placement = self.placement(composite.placement())?;
        let placement_needs = match composite.placement().visible(local_quad) {
            Some(drawn) => {
                self.clip_needs_within(composite.placement().clip(), ClipRegion::rect(drawn))?
            }
            None => PieceNeeds::default(),
        };
        let opacity = group.opacity().get();
        let instances = self.push_instances([InstanceRecord {
            quad: narrow_to_f32(local)?,
            clip_bounds: clip.bounds,
            color: [0.0; 4],
            shape: [ShapeKind::InsideClips.code(), 0, 0, 0],
            clips: clip.words,
            paint: [
                BrushKind::Layer.code(),
                0,
                LayerTint::Plain.code(),
                group.layer().code(),
            ],
            paint_x: narrow_to_f32([0.0, 0.0, 0.0, opacity])?,
            paint_y: [0.0; 4],
            placement,
        }])?;
        let blur = (composite.blur())
            .map(|plan| self.blur(plan, &bounds))
            .transpose()?;
        let mode = match group.layer() {
            GroupLayer::Isolated => group.blend(),
            GroupLayer::StartsFromBelow => BlendMode::Src,
        };
        let route = self.dual_source.route(mode, Coverage::Shared);
        let reads = route.reads_destination().then(|| bounds.clone());
        let shading = self.routed_layer(route, clip.needs.and(placement_needs), &bounds);
        self.data.steps.push(Step::Composite {
            source: composite.source().slot(),
            destination: composite.destination().slot(),
            bounds: bounds.clone(),
            filter,
            blur,
            run: DrawRun {
                shading,
                mode,
                route,
                instances,
                reads,
                scissor: bounds.clone(),
                mask: None,
                image: None,
            },
        });
        Ok(())
    }

    fn routed_layer(
        &mut self,
        route: BlendRoute,
        needs: PieceNeeds,
        drawn: &PixelRange,
    ) -> Shading<Sampling> {
        let needs = needs.shader_features();
        if let Some(workload) = self.routing.workload.as_deref_mut() {
            let shading = DrawnShading {
                brushing: Brushing::Layer,
                route,
                needs,
            };
            workload.count_drawn(shading, Some(drawn));
        }
        Shading::Built(Brushing::Layer, self.routing.partition.group_of(needs))
    }

    pub(super) fn fades_read_through(
        &mut self,
        enclosing: &[OpenedGroup],
        read: &PixelRange,
    ) -> Result<Vec<FadeBelow<Sampling>>, GpuDrawError> {
        OpenedGroup::fades_read_through(enclosing)
            .map(|opened| {
                Ok(FadeBelow {
                    below: opened.below().slot(),
                    mix: self.layer_over(
                        read,
                        GroupLayer::StartsFromBelow,
                        opened.group().opacity(),
                    )?,
                })
            })
            .collect()
    }

    pub(super) fn layer_over(
        &mut self,
        range: &PixelRange,
        layer: GroupLayer,
        opacity: UnitInterval,
    ) -> Result<DrawRun<Sampling>, GpuDrawError> {
        let mode = BlendMode::Src;
        let route = self.dual_source.route(mode, Coverage::Shared);
        let placement = self.placement(Placement::ROOT)?;
        let instances = self.push_instances([InstanceRecord {
            quad: narrow_to_f32(range_edges(range))?,
            clip_bounds: [0.0; 4],
            color: [0.0; 4],
            shape: [ShapeKind::InsideClips.code(), 0, 0, 0],
            clips: [0; 4],
            paint: [
                BrushKind::Layer.code(),
                0,
                LayerTint::Plain.code(),
                layer.code(),
            ],
            paint_x: narrow_to_f32([0.0, 0.0, 0.0, opacity.get()])?,
            paint_y: [0.0; 4],
            placement,
        }])?;
        let shading = self.routed_layer(route, PieceNeeds::default(), range);
        Ok(DrawRun {
            shading,
            mode,
            route,
            instances,
            reads: route.reads_destination().then(|| range.clone()),
            scissor: range.clone(),
            mask: None,
            image: None,
        })
    }

    pub(super) fn blur(
        &mut self,
        plan: BlurPyramidPlan,
        written: &PixelRange,
    ) -> Result<BlurJob, GpuDrawError> {
        let weights = symmetric_kernel(plan)?;
        let kernel_at = self.range().words.next()?;
        for word in &weights {
            self.range().words.append_record(word)?;
        }
        Ok(BlurJob {
            read: plan.read_region(written, self.extent)?,
            written: written.clone(),
            four_x_levels: usize::try_from(plan.four_x_levels())
                .map_err(GpuDrawError::range(CountedValue::BlurLevels))?,
            two_x_levels: usize::try_from(plan.two_x_levels())
                .map_err(GpuDrawError::range(CountedValue::BlurLevels))?,
            edge: plan.edge_mode(),
            radius: plan.residual_radius(),
            kernel_at,
        })
    }
}

fn is_foldable_backdrop<Sampling>(
    backdrop_target: usize,
    blurs: &BackdropBatch<Sampling>,
    following: &[GeometryRun<Sampling>],
    target: usize,
) -> bool {
    backdrop_target == target
        && following.is_empty()
        && blurs.iter().all(|backdrop| backdrop.run.reads.is_none())
}

fn symmetric_kernel(plan: BlurPyramidPlan) -> Result<Vec<[f32; 4]>, GpuDrawError> {
    let kernel = plan.residual_kernel();
    let radius = usize::try_from(plan.residual_radius())
        .map_err(GpuDrawError::range(CountedValue::PixelCoordinate))?;
    kernel[radius..]
        .chunks(4)
        .map(|chunk| {
            Ok(narrow_to_f32([
                chunk[0],
                chunk.get(1).copied().unwrap_or(0.0),
                chunk.get(2).copied().unwrap_or(0.0),
                chunk.get(3).copied().unwrap_or(0.0),
            ])?)
        })
        .collect()
}

#[cfg(test)]
mod tests;
