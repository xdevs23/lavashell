// SPDX-License-Identifier: GPL-3.0-only
use super::{Packing, entry_count, premultiplied};
use crate::error::{CountedValue, VulkanDrawError};
use crate::word_space::{floats, word_index};
use lavashell_draw::{DrawError, GradientKind, GradientSpec, HuePath, InterpolationSpace};
use lavashell_draw_shaders::records::{GradientHeader, GradientStopRecord, words_of};
use lavashell_draw_shaders::shader_codes::{GradientGeometry, ShaderCode, SpaceCoordinates};

const fn coordinates_and_hue(space: InterpolationSpace) -> (SpaceCoordinates, HuePath) {
    match space {
        InterpolationSpace::LinearRec2020 => (SpaceCoordinates::LinearRec2020, HuePath::Shorter),
        InterpolationSpace::Srgb => (SpaceCoordinates::Srgb, HuePath::Shorter),
        InterpolationSpace::Oklab => (SpaceCoordinates::Oklab, HuePath::Shorter),
        InterpolationSpace::Oklch(hue) => (SpaceCoordinates::Oklch, hue),
    }
}

impl Packing<'_> {
    pub(super) fn gradient(&mut self, spec: &GradientSpec) -> Result<u32, DrawError> {
        let (geometry, first, second) = match spec.kind() {
            GradientKind::Linear { start, end } => (
                GradientGeometry::Linear,
                floats([start.x(), start.y(), end.x(), end.y()])?,
                [0.0; 4],
            ),
            GradientKind::Radial { center, radius } => (
                GradientGeometry::Radial,
                floats([center.x(), center.y(), radius.get(), 0.0])?,
                [0.0; 4],
            ),
            GradientKind::Sweep {
                center,
                start_angle,
                span,
                direction,
            } => (
                GradientGeometry::Sweep,
                floats([center.x(), center.y(), start_angle.get(), span.get()])?,
                [f32::from_bits(direction.code()), 0.0, 0.0, 0.0],
            ),
            GradientKind::TwoPointConical {
                start_center,
                start_radius,
                end_center,
                end_radius,
            } => (
                GradientGeometry::TwoPointConical,
                floats([start_center.x(), start_center.y(), start_radius.get(), 0.0])?,
                floats([end_center.x(), end_center.y(), end_radius.get(), 0.0])?,
            ),
        };
        let space = spec.interpolation();
        let (coordinates, hue) = coordinates_and_hue(space);
        let stops = (spec.stops().iter())
            .map(|stop| {
                let color = stop.color();
                let [c0, c1, c2] = space.coordinates_of(color.rgb());
                Ok(GradientStopRecord {
                    coordinates: floats([c0, c1, c2, color.alpha().get()])?,
                    premultiplied: premultiplied(color)?,
                    position: floats([stop.position().get(), 0.0, 0.0, 0.0])?,
                })
            })
            .collect::<Result<Vec<_>, DrawError>>()?;
        let at = self.range().words.next()?;
        let first_stop = (at.checked_add(word_index(words_of::<GradientHeader>())?)).ok_or(
            VulkanDrawError::TooLarge {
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
        let _at_the_end_of_the_words: u32 = self.range().words.push(&header)?;
        for stop in &stops {
            let _after_the_header: u32 = self.range().words.push(stop)?;
        }
        Ok(at)
    }
}
