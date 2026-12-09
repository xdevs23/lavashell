// SPDX-License-Identifier: GPL-3.0-only
use super::Packing;
use crate::error::GpuDrawError;
use crate::frame_inputs::ExternalSamplingKey;
use crate::word_space::{narrow_to_f32, rect_edges};
use lavashell_draw::{ShadowParameters, ShapeId};
use lavashell_draw_shaders::records::ShadowRecord;

impl<Sampling: ExternalSamplingKey> Packing<'_, Sampling> {
    pub(super) fn shadow(
        &mut self,
        params: &ShadowParameters,
        caster: ShapeId,
    ) -> Result<u32, GpuDrawError> {
        let caster = self.shape(caster);
        let [m0, m1, m2, m3, m4, m5] = params.local_from_device().matrix();
        let [top_left, top_right, bottom_right, bottom_left] = (caster.radii())
            .clockwise_from_top_left()
            .map(|radius| [radius.x(), radius.y()]);
        let pair = |[a, b]: [f64; 2], [c, d]: [f64; 2]| narrow_to_f32([a, b, c, d]);
        let record = ShadowRecord {
            x_row: narrow_to_f32([m0, m2, m4, params.sigma().get()])?,
            y_row: narrow_to_f32([m1, m3, m5, params.reach()])?,
            caster: narrow_to_f32(rect_edges(caster.rect()))?,
            upper_corners: pair(top_left, top_right)?,
            lower_corners: pair(bottom_right, bottom_left)?,
        };
        self.range().words.push(&record)
    }
}
