// SPDX-License-Identifier: GPL-3.0-only
use super::{Packing, local_edges, premultiplied, range_edges};
use crate::blend_route::Coverage;
use crate::error::{CountedValue, VulkanDrawError};
use crate::programs::Brushing;
use crate::records::{InstanceRecord, floats};
use crate::shader_codes::{BrushKind, LayerTint, ShaderCode, ShapeKind};
use crate::steps::{BlurJob, DrawRun, FadeBelow, Shading, Step};
use lavashell_draw::{
    BackdropBlurPass, BlendMode, BlurPyramidPlan, CompositePass, DrawError, GroupLayer,
    OpenedGroup, PixelRange, Placement, UnitInterval,
};

impl Packing<'_> {
    pub(super) fn backdrop(&mut self, backdrop: &BackdropBlurPass) -> Result<(), DrawError> {
        let Some(written) = backdrop.written().pixel_range(self.extent) else {
            return Ok(());
        };
        let region = self.outline(backdrop.region())?;
        let (clips, clip_bounds) = self.clip(backdrop.clip())?;
        let placement = self.placement(backdrop.placement())?;
        let (tint, color) = match backdrop.tint() {
            Some(tint) => (LayerTint::Tinted, premultiplied(tint)?),
            None => (LayerTint::Plain, [0.0; 4]),
        };
        let instances = self.push_instances([InstanceRecord {
            quad: floats(local_edges(&written, backdrop.placement()))?,
            clip_bounds,
            color,
            shape: [ShapeKind::RoundedRect.code(), region, 0, 0],
            clips,
            paint: [BrushKind::Layer.code(), 0, tint.code(), 0],
            paint_x: [0.0, 0.0, 0.0, 1.0],
            paint_y: [0.0; 4],
            placement,
        }])?;
        let blur = self.blur(backdrop.plan(), &written)?;
        let fades = self.fades_read_through(backdrop.enclosing_groups(), &blur.read)?;
        let route = self
            .pipelines
            .dual_source
            .route(BlendMode::Src, Coverage::Shared);
        self.data.steps.push(Step::Backdrop {
            target: backdrop.target().slot(),
            written: written.clone(),
            fades,
            blur,
            run: DrawRun {
                shading: Shading::Built(Brushing::Layer),
                mode: BlendMode::Src,
                route,
                instances,
                reads: route.reads_destination().then(|| written.clone()),
                scissor: written,
                mask: None,
                image: None,
            },
        });
        Ok(())
    }

    pub(super) fn composite(&mut self, composite: &CompositePass) -> Result<(), DrawError> {
        let Some(bounds) = composite.bounds().pixel_range(self.extent) else {
            return Ok(());
        };
        let group = composite.group();
        let filter = (composite.program())
            .map(|call| self.filter_run(call, &bounds))
            .transpose()?;
        let (clips, clip_bounds) = self.clip(composite.clip())?;
        let placement = self.placement(composite.placement())?;
        let opacity = group.opacity().get();
        let instances = self.push_instances([InstanceRecord {
            quad: floats(local_edges(&bounds, composite.placement()))?,
            clip_bounds,
            color: [0.0; 4],
            shape: [ShapeKind::InsideClips.code(), 0, 0, 0],
            clips,
            paint: [
                BrushKind::Layer.code(),
                0,
                LayerTint::Plain.code(),
                group.layer().code(),
            ],
            paint_x: floats([0.0, 0.0, 0.0, opacity])?,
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
        let route = self.pipelines.dual_source.route(mode, Coverage::Shared);
        let reads = route.reads_destination().then(|| bounds.clone());
        self.data.steps.push(Step::Composite {
            source: composite.source().slot(),
            destination: composite.destination().slot(),
            bounds: bounds.clone(),
            filter,
            blur,
            run: DrawRun {
                shading: Shading::Built(Brushing::Layer),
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

    pub(super) fn fades_read_through(
        &mut self,
        enclosing: &[OpenedGroup],
        read: &PixelRange,
    ) -> Result<Vec<FadeBelow>, DrawError> {
        let fades = (enclosing.iter().rev()).map_while(|opened| {
            let group = opened.group();
            (group.layer() == GroupLayer::StartsFromBelow)
                .then_some((opened.below().slot(), group.opacity()))
        });
        fades
            .map(|(below, opacity)| {
                Ok(FadeBelow {
                    below,
                    mix: self.layer_over(read, GroupLayer::StartsFromBelow, opacity)?,
                })
            })
            .collect()
    }

    pub(super) fn layer_over(
        &mut self,
        range: &PixelRange,
        layer: GroupLayer,
        opacity: UnitInterval,
    ) -> Result<DrawRun, DrawError> {
        let mode = BlendMode::Src;
        let route = self.pipelines.dual_source.route(mode, Coverage::Shared);
        let placement = self.placement(Placement::ROOT)?;
        let instances = self.push_instances([InstanceRecord {
            quad: floats(range_edges(range))?,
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
            paint_x: floats([0.0, 0.0, 0.0, opacity.get()])?,
            paint_y: [0.0; 4],
            placement,
        }])?;
        Ok(DrawRun {
            shading: Shading::Built(Brushing::Layer),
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
    ) -> Result<BlurJob, DrawError> {
        let weights = (plan.residual_kernel().into_iter())
            .map(|weight| floats([weight, 0.0, 0.0, 0.0]))
            .collect::<Result<Vec<_>, _>>()?;
        let kernel_at = self.range().words.next()?;
        for weight in &weights {
            let _after_the_first_weight: u32 = self.range().words.push(weight)?;
        }
        Ok(BlurJob {
            read: plan.read_region(written, self.extent)?,
            levels: usize::try_from(plan.downsample_levels())
                .map_err(VulkanDrawError::range(CountedValue::BlurLevels))?,
            edge: plan.edge_mode(),
            radius: plan.residual_radius(),
            kernel_at,
        })
    }
}
