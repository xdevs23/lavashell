// SPDX-License-Identifier: GPL-3.0-only
use super::*;

#[test]
fn optional_r16f_masks_never_starve_r8_or_rgba8_glyph_pages() -> Result<(), AtlasTestFailure> {
    let face = face()?;
    let side: u32 = 32;
    let glyph_budget = u64::from(side) * u64::from(side) * (1 + 4);
    let mut atlas = GlyphAtlas::new(&Device {
        largest_image_side: side,
        frames: FramesInFlight::default(),
        spare_memory_bytes: Some(glyph_budget),
    });
    let optional_mask = GlyphMask::new(
        0,
        0,
        PixelExtent::new(16, 16)?,
        GlyphMaskPixels::R16F(vec![0; 16 * 16]),
    )?;
    let optional_key = AtlasMaskKey::Glyph(key(face, 99, GlyphMaskKind::Grayscale)?);
    assert_eq!(atlas.try_place_optional(optional_key, &optional_mask), None);
    assert_eq!(atlas.page_count(AtlasFormat::R16F), 0);
    let r8 = atlas.place(key(face, 1, GlyphMaskKind::Grayscale)?, &gray(8, 8)?)?;
    assert!(uploaded(r8).is_some());
    let subpixel = GlyphMask::new(
        0,
        0,
        PixelExtent::new(8, 8)?,
        GlyphMaskPixels::Rgba8(vec![[255; 4]; 64]),
    )?;
    let rgba = atlas.place(key(face, 2, GlyphMaskKind::SubpixelRgb)?, &subpixel)?;
    assert!(uploaded(rgba).is_some());
    Ok(())
}

fn srgb_ramp_pair(
    first: [u8; 3],
    second: [u8; 3],
) -> Result<(AtlasMaskKey, GlyphMask), AtlasTestFailure> {
    use crate::color::{InterpolationSpace, WorkingColor};
    use crate::glyph::{RampEncoding, RampMaskSpec};
    use crate::gradient::{GradientStop, GradientStops};
    use crate::scalar::UnitInterval;

    let stops = GradientStops::new(
        GradientStop::new(
            UnitInterval::ZERO,
            WorkingColor::from_srgb_u8(first[0], first[1], first[2], 255),
        ),
        vec![GradientStop::new(
            UnitInterval::ONE,
            WorkingColor::from_srgb_u8(second[0], second[1], second[2], 255),
        )],
    )?;
    let spec = RampMaskSpec::of_encoding(&stops, InterpolationSpace::Srgb, RampEncoding::SrgbRgba8)
        .ok_or(AtlasTestFailure::Missing("srgb ramp spec"))?;
    let mask = spec
        .rasterize()?
        .ok_or(AtlasTestFailure::Missing("srgb ramp mask"))?;
    Ok((spec.key(), mask))
}

#[test]
fn try_place_all_optional_rolls_back_only_its_own_placements() -> Result<(), AtlasTestFailure> {
    let face = face()?;
    let side = crate::glyph::RAMP_SAMPLES;
    let glyph_budget = u64::from(side) * u64::from(side) * (1 + 4);
    let one_srgb_page = u64::from(side) * u64::from(side) * 4;
    let host = Device {
        largest_image_side: side,
        frames: FramesInFlight::default(),
        spare_memory_bytes: Some(glyph_budget + one_srgb_page),
    };
    let mut atlas = GlyphAtlas::new(&host);

    let (blocker_key, blocker_sample) = srgb_ramp_pair([10, 10, 10], [240, 240, 240])?;
    assert_eq!(blocker_sample.extent().height(), 1);
    let almost_full_extent = PixelExtent::new(side, side - 1)?;
    let almost_full_page = GlyphMask::new(
        0,
        0,
        almost_full_extent,
        GlyphMaskPixels::Rgba8Srgb(vec![[0; 4]; almost_full_extent.pixel_count()]),
    )?;
    assert!(
        atlas
            .try_place_optional(blocker_key.clone(), &almost_full_page)
            .is_some()
    );
    atlas.commit_frame();

    let next_host = Device {
        largest_image_side: side,
        frames: FramesInFlight::new(1, 0)?,
        spare_memory_bytes: Some(glyph_budget),
    };
    atlas.start_frame(&next_host);

    let earlier_key = key(face, 7, GlyphMaskKind::Grayscale)?;
    assert!(uploaded(atlas.place(earlier_key, &gray(8, 8)?)?).is_some());
    assert_eq!(atlas.page_count(AtlasFormat::R8), 1);

    let (first_ramp_key, first_ramp_mask) = srgb_ramp_pair([20, 40, 80], [200, 160, 100])?;
    let (second_ramp_key, second_ramp_mask) = srgb_ramp_pair([80, 200, 120], [220, 60, 180])?;
    assert_eq!(
        atlas.try_place_all_optional(
            [&blocker_key],
            [
                (first_ramp_key.clone(), &first_ramp_mask),
                (second_ramp_key.clone(), &second_ramp_mask),
            ],
        ),
        None
    );

    assert!(atlas.contains_mask(&blocker_key));
    assert!(atlas.contains_mask(&AtlasMaskKey::Glyph(earlier_key)));
    assert_eq!(atlas.page_count(AtlasFormat::R8), 1);
    assert_eq!(atlas.page_count(AtlasFormat::Rgba8Srgb), 1);
    assert!(!atlas.contains_mask(&first_ramp_key));
    assert!(!atlas.contains_mask(&second_ramp_key));
    assert_eq!(atlas.spare_memory_bytes, Some(one_srgb_page));

    atlas.start_frame(&next_host);
    assert!(!atlas.contains_mask(&AtlasMaskKey::Glyph(earlier_key)));
    Ok(())
}
