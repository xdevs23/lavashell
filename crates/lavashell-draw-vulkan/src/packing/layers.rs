// SPDX-License-Identifier: GPL-3.0-only
use super::needs::PieceNeeds;
use super::{Packing, local_edges, premultiplied, range_edges};
use crate::error::{CountedValue, VulkanDrawError};
use crate::steps::{BlurJob, DrawRun, FadeBelow, Shading, Step};
use crate::word_space::floats;
use crate::workload::DrawnShading;
use lavashell_draw::{
    BackdropBlurPass, BlendMode, BlurPyramidPlan, CompositePass, DrawError, GroupLayer,
    OpenedGroup, PixelRange, Placement, UnitInterval,
};
use lavashell_draw_shaders::records::InstanceRecord;
use lavashell_draw_shaders::shader_codes::{BrushKind, LayerTint, ShaderCode, ShapeKind};
use lavashell_draw_shaders::{BlendRoute, Brushing, Coverage};

impl Packing<'_> {
    pub(super) fn backdrop(&mut self, backdrop: &BackdropBlurPass) -> Result<(), DrawError> {
        let Some(written) = backdrop.written().pixel_range(self.extent) else {
            return Ok(());
        };
        let region = self.outline(backdrop.region())?;
        let clip = self.clip(backdrop.clip())?;
        let placement = self.placement(backdrop.placement())?;
        let placement_clip = self.clip(backdrop.placement().clip())?;
        let (tint, color) = match backdrop.tint() {
            Some(tint) => (LayerTint::Tinted, premultiplied(tint)?),
            None => (LayerTint::Plain, [0.0; 4]),
        };
        let instances = self.push_instances([InstanceRecord {
            quad: floats(local_edges(&written, backdrop.placement()))?,
            clip_bounds: clip.bounds,
            color,
            shape: region.filled(),
            clips: clip.words,
            paint: [BrushKind::Layer.code(), 0, tint.code(), 0],
            paint_x: [0.0, 0.0, 0.0, 1.0],
            paint_y: [0.0; 4],
            placement,
        }])?;
        let blur = self.blur(backdrop.plan(), &written)?;
        let fades = self.fades_read_through(backdrop.enclosing_groups(), &blur.read)?;
        let route = (self.pipelines.shapes().dual_source).route(BlendMode::Src, Coverage::Shared);
        let needs = region
            .fill_needs()
            .and(clip.needs)
            .and(placement_clip.needs);
        let shading = self.routed_layer(route, needs, &written);
        self.data.steps.push(Step::Backdrop {
            target: backdrop.target().slot(),
            written: written.clone(),
            fades,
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
        let clip = self.clip(composite.clip())?;
        let placement = self.placement(composite.placement())?;
        let placement_clip = self.clip(composite.placement().clip())?;
        let opacity = group.opacity().get();
        let instances = self.push_instances([InstanceRecord {
            quad: floats(local_edges(&bounds, composite.placement()))?,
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
        let route = self
            .pipelines
            .shapes()
            .dual_source
            .route(mode, Coverage::Shared);
        let reads = route.reads_destination().then(|| bounds.clone());
        let shading = self.routed_layer(route, clip.needs.and(placement_clip.needs), &bounds);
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
    ) -> Shading {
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
    ) -> Result<Vec<FadeBelow>, DrawError> {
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
    ) -> Result<DrawRun, DrawError> {
        let mode = BlendMode::Src;
        let route = self
            .pipelines
            .shapes()
            .dual_source
            .route(mode, Coverage::Shared);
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
