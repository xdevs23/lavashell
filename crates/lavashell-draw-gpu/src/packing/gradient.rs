// SPDX-License-Identifier: GPL-3.0-only
use super::geometry::PackedPaint;
use super::glyphs::OptionalMaskPlacement;
use super::needs::PieceNeeds;
use super::{Packing, entry_count, premultiplied};
use crate::error::{CountedValue, GpuDrawError};
use crate::frame_inputs::ExternalSamplingKey;
use crate::glyph_pages::AtlasPage;
use crate::steps::ImageTexture;
use crate::word_space::{narrow_to_f32, word_index};
use lavashell_draw::{
    AffineTransform, GradientKind, GradientSpec, HuePath, InterpolationSpace, RAMP_SAMPLES,
    RampMaskSpec, narrow_f64_to_f32,
};
use lavashell_draw_shaders::records::{GradientHeader, GradientStopRecord, words_of};
use lavashell_draw_shaders::shader_codes::{
    BrushKind, GradientGeometry, ShaderCode, SpaceCoordinates,
};

fn ramp_geometry(kind: GradientKind) -> Option<(GradientGeometry, AffineTransform)> {
    match kind {
        GradientKind::Linear { start, end } => {
            let dx = end.x() - start.x();
            let dy = end.y() - start.y();
            let length_squared = dx * dx + dy * dy;
            if !length_squared.is_normal() {
                return None;
            }
            let ux = dx / length_squared;
            let uy = dy / length_squared;
            let tx = -(start.x() * ux + start.y() * uy);
            let transform = AffineTransform::new([ux, -uy, uy, ux, tx, 0.0]).ok()?;
            Some((GradientGeometry::Linear, transform))
        }
        GradientKind::Radial { center, radius } => {
            let inv_radius = 1.0 / radius.get();
            if !inv_radius.is_normal() {
                return None;
            }
            let tx = -center.x() * inv_radius;
            let ty = -center.y() * inv_radius;
            let transform =
                AffineTransform::new([inv_radius, 0.0, 0.0, inv_radius, tx, ty]).ok()?;
            Some((GradientGeometry::Radial, transform))
        }
        GradientKind::Sweep { .. } | GradientKind::TwoPointConical { .. } => None,
    }
}

const fn coordinates_and_hue(space: InterpolationSpace) -> (SpaceCoordinates, HuePath) {
    match space {
        InterpolationSpace::LinearRec2020 => (SpaceCoordinates::LinearRec2020, HuePath::Shorter),
        InterpolationSpace::Srgb => (SpaceCoordinates::Srgb, HuePath::Shorter),
        InterpolationSpace::Oklab => (SpaceCoordinates::Oklab, HuePath::Shorter),
        InterpolationSpace::Oklch(hue) => (SpaceCoordinates::Oklch, hue),
    }
}

impl<Sampling: ExternalSamplingKey> Packing<'_, Sampling> {
    pub(super) fn try_ramp_paint(
        &mut self,
        spec: &GradientSpec,
        paint_from_local: AffineTransform,
    ) -> Result<Option<PackedPaint<Sampling>>, GpuDrawError> {
        if self.atlas.largest_page_side() < RAMP_SAMPLES {
            return Ok(None);
        }
        let Some((geometry, ramp_from_paint)) = ramp_geometry(spec.kind()) else {
            return Ok(None);
        };
        let Ok(from_local) = ramp_from_paint.concat(paint_from_local) else {
            return Ok(None);
        };
        if (from_local.matrix().into_iter()).any(|entry| narrow_f64_to_f32(entry).is_err()) {
            return Ok(None);
        }
        let Some(ramp) = RampMaskSpec::of(spec.stops(), spec.interpolation()) else {
            return Ok(None);
        };
        if self.data.rejected_ramps.get(ramp.ramp_key()).is_some() {
            return Ok(None);
        }
        let slot = match self.place_optional_mask(ramp.key(), || ramp.rasterize())? {
            OptionalMaskPlacement::Placed(slot) => slot,
            OptionalMaskPlacement::Empty => {
                self.data.rejected_ramps.insert(ramp.ramp_key().clone(), ());
                return Ok(None);
            }
            OptionalMaskPlacement::Fallback => return Ok(None),
        };
        let page_side = f64::from(slot.page_side);
        let u_origin = (f64::from(slot.left) + 0.5) / page_side;
        let u_scale = f64::from(slot.width - 1) / page_side;
        let v_center = (f64::from(slot.top) + 0.5) / page_side;
        Ok(Some(PackedPaint {
            paint: [
                BrushKind::Ramp.code(),
                geometry.code(),
                spec.extend().code(),
                0,
            ],
            color: narrow_to_f32([u_origin, u_scale, v_center, 0.0])?,
            from_local,
            image: Some(ImageTexture::Atlas(AtlasPage::of(&slot))),
            needs: PieceNeeds::default(),
        }))
    }

    pub(super) fn gradient(&mut self, spec: &GradientSpec) -> Result<u32, GpuDrawError> {
        let (geometry, first, second) = match spec.kind() {
            GradientKind::Linear { start, end } => (
                GradientGeometry::Linear,
                narrow_to_f32([start.x(), start.y(), end.x(), end.y()])?,
                [0.0; 4],
            ),
            GradientKind::Radial { center, radius } => (
                GradientGeometry::Radial,
                narrow_to_f32([center.x(), center.y(), radius.get(), 0.0])?,
                [0.0; 4],
            ),
            GradientKind::Sweep {
                center,
                start_angle,
                span,
                direction,
            } => (
                GradientGeometry::Sweep,
                narrow_to_f32([center.x(), center.y(), start_angle.get(), span.get()])?,
                [f32::from_bits(direction.code()), 0.0, 0.0, 0.0],
            ),
            GradientKind::TwoPointConical {
                start_center,
                start_radius,
                end_center,
                end_radius,
            } => (
                GradientGeometry::TwoPointConical,
                narrow_to_f32([start_center.x(), start_center.y(), start_radius.get(), 0.0])?,
                narrow_to_f32([end_center.x(), end_center.y(), end_radius.get(), 0.0])?,
            ),
        };
        let space = spec.interpolation();
        let (coordinates, hue) = coordinates_and_hue(space);
        let stops = (spec.stops().iter())
            .map(|stop| {
                let color = stop.color();
                let [c0, c1, c2] = space.coordinates_of(color.rgb());
                Ok(GradientStopRecord {
                    coordinates: narrow_to_f32([c0, c1, c2, color.alpha().get()])?,
                    premultiplied: premultiplied(color)?,
                    position: narrow_to_f32([stop.position().get(), 0.0, 0.0, 0.0])?,
                })
            })
            .collect::<Result<Vec<_>, GpuDrawError>>()?;
        let at = self.range().words.next()?;
        let first_stop = (at.checked_add(word_index(words_of::<GradientHeader>())?)).ok_or(
            GpuDrawError::TooLarge {
                value: CountedValue::FrameDataWords,
            },
        )?;
        let header = GradientHeader {
            codes: [
                geometry.code(),
                spec.extend().code(),
                coordinates.code(),
                hue.code(),
            ],
            stops: [first_stop, entry_count(stops.len())?, 0, 0],
            first,
            second,
        };
        self.range().words.append_record(&header)?;
        for stop in &stops {
            self.range().words.append_record(stop)?;
        }
        Ok(at)
    }
}

#[cfg(test)]
mod tests;
