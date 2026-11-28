// SPDX-License-Identifier: GPL-3.0-only
use super::{Packing, premultiplied, range_edges};
use crate::error::{CountedValue, VulkanDrawError};
use crate::programs::Brushing;
use crate::records::{InstanceRecord, floats, push_record, word_index};
use crate::shader_codes::{BrushKind, LayerTint, ShaderCode, ShapeKind};
use crate::steps::{BlurJob, DrawRun, Step};
use lavashell_draw::{
    BackdropBlurPass, BlendMode, BlurPyramidPlan, CompositePass, DrawError, PixelRange,
};

impl Packing<'_> {
    pub(super) fn backdrop(&mut self, backdrop: &BackdropBlurPass) -> Result<(), DrawError> {
        let Some(written) = backdrop.written().pixel_range(self.extent) else {
            return Ok(());
        };
        let region = self.outline(backdrop.region())?;
        let (clips, clip_bounds) = self.clip(backdrop.clip())?;
        let (tint, color) = match backdrop.tint() {
            Some(tint) => (LayerTint::Tinted, premultiplied(tint)?),
            None => (LayerTint::Plain, [0.0; 4]),
        };
        let instances = self.push_instances([InstanceRecord {
            quad: floats(range_edges(&written))?,
            clip_bounds,
            color,
            shape: [ShapeKind::RoundedRect.code(), region, 0, 0],
            clips,
            paint: [BrushKind::Layer.code(), 0, tint.code(), 0],
            paint_x: [0.0, 0.0, 0.0, 1.0],
            paint_y: [0.0; 4],
        }])?;
        let blur = self.blur(backdrop.plan(), &written)?;
        self.data.steps.push(Step::Backdrop {
            target: backdrop.target().slot(),
            written,
            blur,
            run: DrawRun {
                brushing: Brushing::Layer,
                mode: BlendMode::Src,
                route: self.dual_source.route(BlendMode::Src),
                instances,
                reads: None,
            },
        });
        Ok(())
    }

    pub(super) fn composite(&mut self, composite: &CompositePass) -> Result<(), DrawError> {
        let Some(bounds) = composite.bounds().pixel_range(self.extent) else {
            return Ok(());
        };
        let (clips, clip_bounds) = self.clip(composite.clip())?;
        let opacity = composite.opacity().get();
        let instances = self.push_instances([InstanceRecord {
            quad: floats(range_edges(&bounds))?,
            clip_bounds,
            color: [0.0; 4],
            shape: [ShapeKind::InsideClips.code(), 0, 0, 0],
            clips,
            paint: [BrushKind::Layer.code(), 0, LayerTint::Plain.code(), 0],
            paint_x: floats([0.0, 0.0, 0.0, opacity])?,
            paint_y: [0.0; 4],
        }])?;
        let blur = (composite.blur())
            .map(|plan| self.blur(plan, &bounds))
            .transpose()?;
        let route = self.dual_source.route(composite.blend());
        let reads = route.reads_destination().then(|| bounds.clone());
        self.data.steps.push(Step::Composite {
            source: composite.source().slot(),
            destination: composite.destination().slot(),
            bounds,
            blur,
            run: DrawRun {
                brushing: Brushing::Layer,
                mode: composite.blend(),
                route,
                instances,
                reads,
            },
        });
        Ok(())
    }

    fn blur(&mut self, plan: BlurPyramidPlan, written: &PixelRange) -> Result<BlurJob, DrawError> {
        let weights = (plan.residual_kernel().into_iter())
            .map(|weight| floats([weight, 0.0, 0.0, 0.0]))
            .collect::<Result<Vec<_>, _>>()?;
        let kernel_at = word_index(self.data.paints.len())?;
        for weight in &weights {
            let _after_the_first_weight: u32 = push_record(&mut self.data.paints, weight)?;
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
