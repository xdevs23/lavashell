// SPDX-License-Identifier: GPL-3.0-only
use super::{gradient, solid};
use crate::error::GpuDrawError;
use crate::packing::test_support::pack_specialized;
use lavashell_draw::{
    Clip, ClipShape, ClipSide, CornerRadii, PixelRect, RetainedLeaf, RoundedRect,
};
use lavashell_draw_shaders::MenuGroup;
use lavashell_draw_shaders::shader_codes::{BrushKind, ShaderCode, ShapeKind};

#[test]
fn sharp_rect_matching_or_enclosing_rounded_clip_promotes_to_split_axis_rounded_rect()
-> Result<(), GpuDrawError> {
    let card_rect = PixelRect::from_edges(20.0, 20.0, 220.0, 140.0)?;
    let card_clip = RoundedRect::new(card_rect, CornerRadii::uniform(16.0)?);
    let sharp_same = RoundedRect::sharp(card_rect);
    let sharp_oversized = RoundedRect::sharp(PixelRect::from_edges(0.0, 0.0, 300.0, 200.0)?);
    let fractional_rect = PixelRect::from_edges(240.5, 20.25, 420.5, 140.75)?;
    let fractional_clip = RoundedRect::new(fractional_rect, CornerRadii::uniform(14.0)?);
    let fractional_sharp = RoundedRect::sharp(fractional_rect);
    let grad = gradient()?;

    let packed = pack_specialized(512, |leaf| {
        leaf.clipped(card_clip, |inside| {
            inside.fill_rounded_rect(sharp_same, solid());
            inside.fill_rounded_rect(sharp_oversized, grad);
        });
        leaf.clipped(fractional_clip, |inside| {
            inside.fill_rounded_rect(fractional_sharp, solid());
        });
        Ok(())
    })?;
    assert_eq!(
        packed.groups(),
        [
            MenuGroup::AxisRounded.group(),
            MenuGroup::Rects.group(),
            MenuGroup::AxisRounded.group(),
        ]
    );
    assert!(packed.clips.iter().all(|words| *words == [0; 4]));
    let solid_instances = &packed.runs[0].1;
    let solid_rects = solid_instances
        .iter()
        .filter(|instance| {
            instance.shape[0] == ShapeKind::Rect.code()
                && instance.shape[2] == 1
                && instance.paint[0] == BrushKind::Solid.code()
        })
        .count();
    let solid_rims = solid_instances
        .iter()
        .filter(|instance| {
            instance.shape[0] == ShapeKind::AxisRoundedRect.code()
                && instance.paint[0] == BrushKind::Solid.code()
        })
        .count();
    assert!(solid_rects >= 6);
    assert!(solid_rims >= 8);
    assert_eq!(solid_rects + solid_rims, solid_instances.len());
    assert!(packed.runs[1].1.len() >= 3);
    assert!(packed.runs[1].1.iter().all(|instance| {
        instance.shape[0] == ShapeKind::Rect.code()
            && instance.shape[2] == 1
            && instance.paint[0] == BrushKind::Ramp.code()
    }));
    assert!(packed.runs[2].1.len() >= 4);
    assert!(packed.runs[2].1.iter().all(|instance| {
        instance.shape[0] == ShapeKind::AxisRoundedRect.code()
            && instance.paint[0] == BrushKind::Ramp.code()
    }));
    Ok(())
}

#[test]
fn sharp_rect_under_nested_enclosing_clips_and_retained_placement_clip_coalesces_in_axis_rounded()
-> Result<(), GpuDrawError> {
    let outer = RoundedRect::new(
        PixelRect::from_edges(10.0, 10.0, 240.0, 180.0)?,
        CornerRadii::uniform(20.0)?,
    );
    let inner = RoundedRect::new(
        PixelRect::from_edges(30.0, 30.0, 210.0, 150.0)?,
        CornerRadii::uniform(12.0)?,
    );
    let sharp = RoundedRect::sharp(PixelRect::from_edges(30.0, 30.0, 210.0, 150.0)?);
    let leaf = RetainedLeaf::record(|recorded| {
        recorded.clipped(inner, |inside| {
            inside.fill_rounded_rect(sharp, solid());
        });
    })?;
    let packed = pack_specialized(256, |draft| {
        draft.clipped(outer, |inside| {
            inside.place_retained(&leaf);
        });
        Ok(())
    })?;
    assert_eq!(packed.groups(), [MenuGroup::AxisRounded.group()]);
    assert!(packed.clips.iter().all(|words| *words == [0; 4]));
    let instances = &packed.runs[0].1;
    let rects = instances
        .iter()
        .filter(|instance| instance.shape[0] == ShapeKind::Rect.code() && instance.shape[2] == 1)
        .count();
    let rims = instances
        .iter()
        .filter(|instance| instance.shape[0] == ShapeKind::AxisRoundedRect.code())
        .count();
    assert_ne!(rects, 0);
    assert_ne!(rims, 0);
    assert_eq!(rects + rims, instances.len());
    Ok(())
}

#[test]
fn centered_band_under_concentric_rounded_clip_promotes_and_splits_to_rect_strips_and_axis_band_corners()
-> Result<(), GpuDrawError> {
    let clip = RoundedRect::new(
        PixelRect::from_edges(40.0, 40.0, 240.0, 180.0)?,
        CornerRadii::uniform(20.0)?,
    );
    let outer = RoundedRect::new(
        PixelRect::from_edges(38.0, 38.0, 242.0, 182.0)?,
        CornerRadii::uniform(22.0)?,
    );
    let inner = RoundedRect::new(
        PixelRect::from_edges(42.0, 42.0, 238.0, 178.0)?,
        CornerRadii::uniform(18.0)?,
    );
    let packed = pack_specialized(512, |leaf| {
        leaf.clipped(clip, |inside| {
            inside.fill_band(outer, inner, solid());
        });
        Ok(())
    })?;
    assert_eq!(packed.groups(), [MenuGroup::AxisRounded.group()]);
    assert!(packed.clips.iter().all(|words| *words == [0; 4]));
    let rect_strips = packed.runs[0]
        .1
        .iter()
        .filter(|instance| instance.shape[0] == ShapeKind::Rect.code())
        .count();
    let corner_bands = packed.runs[0]
        .1
        .iter()
        .filter(|instance| instance.shape[0] == ShapeKind::AxisBand.code())
        .count();
    assert_eq!(rect_strips, 4);
    assert!(corner_bands >= 4);
    assert_eq!(rect_strips + corner_bands, packed.runs[0].1.len());
    Ok(())
}

#[test]
fn sharp_rect_with_outside_cutout_clip_stays_in_clipped() -> Result<(), GpuDrawError> {
    let card_rect = PixelRect::from_edges(20.0, 20.0, 220.0, 140.0)?;
    let card_clip = RoundedRect::new(card_rect, CornerRadii::uniform(16.0)?);
    let cutout = Clip {
        shape: ClipShape::RoundedRect(RoundedRect::new(
            PixelRect::from_edges(80.0, 60.0, 140.0, 100.0)?,
            CornerRadii::uniform(8.0)?,
        )),
        side: ClipSide::Outside,
    };
    let packed = pack_specialized(256, |leaf| {
        leaf.clipped(card_clip, |inside| {
            inside.clipped(cutout, |around| {
                around.fill_rounded_rect(RoundedRect::sharp(card_rect), solid());
            });
        });
        Ok(())
    })?;
    assert_eq!(packed.groups(), [MenuGroup::Clipped.group()]);
    Ok(())
}

fn assert_clipped_pixels_exact(
    rects: &[PixelRect],
    visible: [u32; 4],
    shape: RoundedRect,
    clip: RoundedRect,
    hole: Option<RoundedRect>,
) -> Result<(), GpuDrawError> {
    use crate::packing::axis_rrect::split::is_strictly_outside;
    use crate::packing::axis_rrect::{AxisRrectGeometry, Containment};
    use crate::packing::geometry::rect_area;
    use lavashell_draw::{AffineTransform, DrawError, RoundedRectShape};

    let to_geo = |rrect: RoundedRect| -> Result<AxisRrectGeometry, DrawError> {
        let shape = RoundedRectShape::new(rrect, AffineTransform::IDENTITY)?;
        AxisRrectGeometry::of(&shape).ok_or(DrawError::TransformOverflow)
    };
    let shape_geo = to_geo(shape)?;
    let clip_geo = to_geo(clip)?;
    let hole_geo = hole.map(to_geo).transpose()?;

    let [x0, y0, x1, y1] = visible;
    let visible_rect =
        PixelRect::from_edges(f64::from(x0), f64::from(y0), f64::from(x1), f64::from(y1))?;
    let mut covered_pixels = 0_u32;
    let mut culled_pixels = 0_u32;
    for row in y0..y1 {
        let y = f64::from(row);
        for col in x0..x1 {
            let x = f64::from(col);
            let pixel = PixelRect::from_edges(x, y, x + 1.0, y + 1.0)?;
            let hits = rects.iter().filter(|&&rect| rect.overlaps(pixel)).count();
            if hits == 0 {
                let in_hole = hole_geo
                    .as_ref()
                    .map(|inner| inner.contains_rect(pixel))
                    .transpose()?
                    == Some(Containment::Enclosed);
                assert!(
                    is_strictly_outside(&shape_geo, pixel)
                        || is_strictly_outside(&clip_geo, pixel)
                        || in_hole,
                    "dropped visible pixel ({x}, {y})"
                );
                culled_pixels += 1;
            } else {
                assert_eq!(hits, 1, "pixel ({x}, {y}) covered {hits} times");
                covered_pixels += 1;
            }
        }
    }
    let total_area: f64 = rects.iter().copied().map(rect_area).sum();
    assert_eq!(total_area, f64::from(covered_pixels));
    assert_eq!(
        total_area + f64::from(culled_pixels),
        rect_area(visible_rect)
    );
    Ok(())
}

#[test]
fn clipped_rounded_rect_and_partial_sharp_rect_split_interior_to_rects_and_corners_to_axis_rounded()
-> Result<(), GpuDrawError> {
    use crate::packing::geometry::rect_area;
    use crate::packing::test_support::{assert_pairwise_disjoint, quad_rect};

    let clip = RoundedRect::new(
        PixelRect::from_edges(20.0, 20.0, 220.0, 180.0)?,
        CornerRadii::uniform(20.0)?,
    );
    let card = RoundedRect::new(
        PixelRect::from_edges(40.0, 40.0, 240.0, 200.0)?,
        CornerRadii::uniform(12.0)?,
    );
    let header = RoundedRect::sharp(PixelRect::from_edges(20.0, 20.0, 220.0, 70.0)?);

    let card_packed = pack_specialized(256, |leaf| {
        leaf.clipped(clip, |inside| {
            inside.fill_rounded_rect(card, solid());
        });
        Ok(())
    })?;
    assert_eq!(card_packed.groups(), [MenuGroup::AxisRounded.group()]);
    let card_rects: Vec<PixelRect> = card_packed
        .runs
        .iter()
        .flat_map(|(_, instances)| instances.iter())
        .map(|instance| quad_rect(instance.quad))
        .collect::<Result<_, _>>()?;
    assert_pairwise_disjoint(&card_rects);
    assert_clipped_pixels_exact(&card_rects, [40, 40, 220, 180], card, clip, None)?;
    let card_rects_area: f64 = card_packed.runs[0]
        .1
        .iter()
        .filter(|instance| instance.shape[0] == ShapeKind::Rect.code())
        .map(|instance| quad_rect(instance.quad).map(rect_area))
        .collect::<Result<Vec<_>, _>>()?
        .into_iter()
        .sum();
    assert_eq!(card_rects_area, 180.0 * 140.0 - 12.0 * 12.0 - 20.0 * 20.0);

    let header_packed = pack_specialized(256, |leaf| {
        leaf.clipped(clip, |inside| {
            inside.fill_rounded_rect(header, solid());
        });
        Ok(())
    })?;
    assert_eq!(header_packed.groups(), [MenuGroup::AxisRounded.group()]);
    let header_rects: Vec<PixelRect> = header_packed
        .runs
        .iter()
        .flat_map(|(_, instances)| instances.iter())
        .map(|instance| quad_rect(instance.quad))
        .collect::<Result<_, _>>()?;
    assert_pairwise_disjoint(&header_rects);
    assert_clipped_pixels_exact(&header_rects, [20, 20, 220, 70], header, clip, None)?;
    let header_rects_area: f64 = header_packed.runs[0]
        .1
        .iter()
        .filter(|instance| instance.shape[0] == ShapeKind::Rect.code())
        .map(|instance| quad_rect(instance.quad).map(rect_area))
        .collect::<Result<Vec<_>, _>>()?
        .into_iter()
        .sum();
    assert_eq!(header_rects_area, 200.0 * 50.0 - 2.0 * 20.0 * 20.0);
    Ok(())
}

#[test]
fn clipped_axis_band_routes_unclipped_strips_to_axis_rounded_and_overlapping_corner_to_clipped()
-> Result<(), GpuDrawError> {
    use crate::packing::test_support::{assert_pairwise_disjoint, quad_rect};

    let clip = RoundedRect::new(
        PixelRect::from_edges(20.0, 20.0, 220.0, 180.0)?,
        CornerRadii::uniform(24.0)?,
    );
    let outer = RoundedRect::new(
        PixelRect::from_edges(20.0, 20.0, 180.0, 140.0)?,
        CornerRadii::uniform(16.0)?,
    );
    let inner = RoundedRect::new(
        PixelRect::from_edges(26.0, 26.0, 174.0, 134.0)?,
        CornerRadii::uniform(10.0)?,
    );
    let packed = pack_specialized(256, |leaf| {
        leaf.clipped(clip, |inside| {
            inside.fill_band(outer, inner, solid());
        });
        Ok(())
    })?;
    assert_eq!(
        packed.groups(),
        [MenuGroup::AxisRounded.group(), MenuGroup::Clipped.group()]
    );
    let mut rects = Vec::new();
    for (group, instances) in &packed.runs {
        for instance in instances {
            rects.push(quad_rect(instance.quad)?);
            if *group == MenuGroup::AxisRounded.group() {
                assert_eq!(instance.shape[0], ShapeKind::AxisBand.code());
            } else {
                assert_eq!(instance.shape[0], ShapeKind::Band.code());
            }
        }
    }
    assert_pairwise_disjoint(&rects);
    assert_clipped_pixels_exact(&rects, [20, 20, 180, 140], outer, clip, Some(inner))?;
    Ok(())
}

#[test]
fn clipped_destination_reading_rounded_rect_falls_back_without_splitting_into_clipped_groups()
-> Result<(), GpuDrawError> {
    use lavashell_draw::BlendMode;

    let clip = RoundedRect::new(
        PixelRect::from_edges(20.0, 20.0, 220.0, 180.0)?,
        CornerRadii::uniform(20.0)?,
    );
    let card = RoundedRect::new(
        PixelRect::from_edges(20.0, 20.0, 160.0, 120.0)?,
        CornerRadii::uniform(12.0)?,
    );
    let packed = pack_specialized(256, |leaf| {
        leaf.clipped(clip, |inside| {
            inside.fill_rounded_rect(card, solid().with_blend(BlendMode::Multiply));
        });
        Ok(())
    })?;
    assert_eq!(packed.groups(), [MenuGroup::Clipped.group()]);
    Ok(())
}
