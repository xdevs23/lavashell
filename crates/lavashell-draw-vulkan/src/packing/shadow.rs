// SPDX-License-Identifier: GPL-3.0-only
use super::Packing;
use crate::word_space::{floats, rect_edges};
use lavashell_draw::{DrawError, ShadowParameters, ShapeId};
use lavashell_draw_shaders::records::ShadowRecord;

impl Packing<'_> {
    pub(super) fn shadow(
        &mut self,
        params: &ShadowParameters,
        caster: ShapeId,
    ) -> Result<u32, DrawError> {
        let caster = self.shape(caster);
        let [m0, m1, m2, m3, m4, m5] = params.local_from_device().matrix();
        let [top_left, top_right, bottom_right, bottom_left] = (caster.radii())
            .clockwise_from_top_left()
            .map(|radius| [radius.x(), radius.y()]);
        let pair = |[a, b]: [f64; 2], [c, d]: [f64; 2]| floats([a, b, c, d]);
        let record = ShadowRecord {
            x_row: floats([m0, m2, m4, params.sigma().get()])?,
            y_row: floats([m1, m3, m5, params.reach()])?,
            caster: floats(rect_edges(caster.rect()))?,
            upper_corners: pair(top_left, top_right)?,
            lower_corners: pair(bottom_right, bottom_left)?,
        };
        Ok(self.range().words.push(&record)?)
    }
}
