// SPDX-License-Identifier: GPL-3.0-only
use super::{BackdropDomain, BackdropSurface, LayerRunSpec};
use crate::error::GpuDrawError;
use crate::frame_inputs::ExternalSamplingKey;
use crate::packing::Packing;
use crate::packing::axis_rrect::{AxisRrectGeometry, split_axis_quads_for};
use crate::packing::geometry::{quads_bounds, quads_bounds_f32};
use crate::packing::needs::PieceNeeds;
use crate::packing::outlines::{rect_is_integer_covered, rect_shape_words_for};
use crate::pixel_ranges::non_empty_overlap;
use crate::steps::DrawRun;
use crate::word_space::{narrow_to_f32, rect_edges};
use lavashell_draw::{
    BackdropBlurPass, BlendMode, DrawError, PixelExtent, PixelRange, PixelRect, Placement,
};
use lavashell_draw_shaders::records::AxisRrectRecord;
use lavashell_draw_shaders::shader_codes::{ShaderCode, ShapeKind};
use lavashell_draw_shaders::{BlendRoute, Coverage, ShaderFeature};

#[derive(Clone, Copy)]
pub(super) struct AxisBackdropShape {
    pub(super) geometry: AxisRrectGeometry,
    pub(super) record: AxisRrectRecord,
    pub(super) is_sharp: bool,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum OverwriteCoverage {
    Full,
    Partial,
}

impl<Sampling: ExternalSamplingKey> Packing<'_, Sampling> {
    pub(super) fn axis_backdrop_runs(
        &mut self,
        backdrop: &BackdropBlurPass,
        domain: BackdropDomain<'_>,
        shape: AxisBackdropShape,
        surface: BackdropSurface,
    ) -> Result<Vec<DrawRun<Sampling>>, GpuDrawError> {
        let clip = domain.clip.without_redundant_box_clip(shape.record.bounds);
        let packed = self.store_axis_rrect(backdrop.region(), shape.record, shape.is_sharp)?;
        let (interior, rim) = if shape.is_sharp {
            (vec![domain.local_quad], Vec::new())
        } else {
            let split = split_axis_quads_for(&shape.geometry, shape.record, &[domain.local_quad])?;
            (split.interior, split.rim)
        };
        let interior_run = if let Some(scissor) =
            placed_range(&interior, backdrop.placement(), domain.written, self.extent)
        {
            let interior_clip = match quads_bounds_f32(interior.iter().copied())? {
                Some(bounds) => clip.without_redundant_box_clip(bounds),
                None => clip,
            };
            let rect_shape = rect_shape_words_for(packed.at, shape.record.bounds, &interior)?;
            let overwrite = rect_is_integer_covered(rect_shape)
                && !interior_clip.has_box_clip()
                && placement_clip_coverage(backdrop.placement(), &interior)?
                    == OverwriteCoverage::Full;
            let route = if overwrite {
                BlendRoute::Overwrite
            } else {
                self.dual_source.route(BlendMode::Src, Coverage::Shared)
            };
            let interior_needs = if overwrite {
                PieceNeeds::default()
            } else {
                PieceNeeds::for_rect_shape(rect_shape)
                    .and(interior_clip.coverage_needs())
                    .and(domain.placement_needs)
            };
            Some(self.layer_run(
                &interior,
                surface,
                LayerRunSpec {
                    shape: rect_shape,
                    clip: interior_clip,
                    route,
                    needs: interior_needs,
                },
                scissor,
            )?)
        } else {
            None
        };
        let rim_run = if let Some(scissor) =
            placed_range(&rim, backdrop.placement(), domain.written, self.extent)
        {
            let rim_shape = [ShapeKind::AxisRoundedRect.code(), packed.at, 0, 0];
            let route = self.dual_source.route(BlendMode::Src, Coverage::Shared);
            Some(self.layer_run(
                &rim,
                surface,
                LayerRunSpec {
                    shape: rim_shape,
                    clip,
                    route,
                    needs: PieceNeeds::feature(ShaderFeature::AxisRounded),
                },
                scissor,
            )?)
        } else {
            None
        };
        let runs = if rim_run.as_ref().is_some_and(|run| run.reads.is_some()) {
            [rim_run, interior_run]
        } else {
            [interior_run, rim_run]
        };
        Ok(runs.into_iter().flatten().collect())
    }
}

fn placed_range(
    quads: &[PixelRect],
    placement: Placement,
    written: &PixelRange,
    extent: PixelExtent,
) -> Option<PixelRange> {
    let bounds = quads_bounds(quads.iter().copied())?;
    let placed = placement.visible(bounds)?;
    let range = placed.pixel_range(extent)?;
    non_empty_overlap(&range, written)
}

fn placement_clip_coverage(
    placement: Placement,
    interior: &[PixelRect],
) -> Result<OverwriteCoverage, DrawError> {
    let Some(bounds) = placement.clip().and_then(|clip| clip.bounds()) else {
        return Ok(OverwriteCoverage::Full);
    };
    let clip_bounds = narrow_to_f32(rect_edges(bounds))?;
    if clip_bounds[0] < clip_bounds[2]
        && clip_bounds[1] < clip_bounds[3]
        && clip_bounds.iter().all(|edge| edge.fract() == 0.0)
    {
        return Ok(OverwriteCoverage::Full);
    }
    let [dx, dy] = placement.offset().map(f64::from);
    for &quad in interior {
        let [min_x, min_y, max_x, max_y] = rect_edges(quad);
        if f64::from(clip_bounds[0]) > min_x + dx
            || f64::from(clip_bounds[1]) > min_y + dy
            || f64::from(clip_bounds[2]) < max_x + dx
            || f64::from(clip_bounds[3]) < max_y + dy
        {
            return Ok(OverwriteCoverage::Partial);
        }
    }
    Ok(OverwriteCoverage::Full)
}
