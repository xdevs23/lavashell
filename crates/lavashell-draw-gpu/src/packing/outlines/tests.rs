// SPDX-License-Identifier: GPL-3.0-only
mod exact_containment;

use super::*;
use crate::packing::test_support::{PackedSpecialized, pack_specialized};
use lavashell_draw::{
    AffineTransform, BackdropBlur, BlurEdgeMode, Clip, ClipShape, ClipSide, CornerRadii,
    CornerRadius, FillRule, GlyphFaceId, GlyphMask, GlyphMaskKey, GlyphMaskKind, GlyphMaskPixels,
    GlyphMasks, GlyphPositioning, GlyphRun, GradientExtend, GradientKind, GradientSpec,
    GradientStop, GradientStops, Group, InterpolationSpace, LeafDraft, Paint, PathCommand,
    PathContour, PathData, PixelExtent, PixelRect, PositionedGlyph, PositiveScalar, RetainedLeaf,
    RoundedRect, RoundedShadow, RunGlyph, ScalarError, ShadowInterior, UnitInterval, VectorPoint,
    WorkingColor,
};
use lavashell_draw_shaders::MenuGroup;
use lavashell_draw_shaders::shader_codes::{ShaderCode, ShapeKind};
use lavashell_error_chain::erased_failure::ErasedFailure;
use lavashell_error_chain::next_step::{NamesNextStep, NextStep};
use std::sync::Arc;

fn fill_of(radii: CornerRadii, transform: AffineTransform) -> Result<OutlineFill, GpuDrawError> {
    let rect = PixelRect::from_edges(10.25, 20.5, 130.75, 96.125)?;
    let shape = RoundedRectShape::new(RoundedRect::new(rect, radii), transform)?;
    Ok(OutlineRecords::of(&shape)?.fill())
}

fn sharp() -> Result<CornerRadii, DrawError> {
    CornerRadii::uniform(0.0)
}

#[test]
fn a_sharp_rect_under_a_scale_and_a_translation_fills_its_bounds_as_a_sharp_rect()
-> Result<(), GpuDrawError> {
    let placed =
        AffineTransform::translation(7.5, -3.25)?.concat(AffineTransform::scale(1.5, -2.0)?)?;
    for transform in [AffineTransform::IDENTITY, placed] {
        assert_eq!(fill_of(sharp()?, transform)?, OutlineFill::Sharp);
    }
    Ok(())
}

#[test]
fn a_rect_with_one_rounded_corner_keeps_its_rounded_outline() -> Result<(), GpuDrawError> {
    let zero = CornerRadius::elliptical(0.0, 0.0)?;
    let radii = CornerRadii::new(zero, zero, CornerRadius::elliptical(4.0, 2.0)?, zero);
    assert_eq!(
        fill_of(radii, AffineTransform::IDENTITY)?,
        OutlineFill::Rounded
    );
    Ok(())
}

#[test]
fn a_rotated_sharp_rect_keeps_its_rounded_outline() -> Result<(), GpuDrawError> {
    assert_eq!(
        fill_of(sharp()?, AffineTransform::rotation(0.3)?)?,
        OutlineFill::Rounded
    );
    Ok(())
}

#[test]
fn a_single_band_short_of_the_bounds_keeps_the_rounded_outline() {
    let records = OutlineRecords {
        header: CountedRecordHeader {
            bounds: [0.0, 0.0, 8.0, 8.0],
            count: [0, 1, 0, 0],
        },
        pieces: Vec::new(),
        bands: vec![[0.0, 0.5, 8.0, 8.0]],
        inscribed_bands: [None, None],
    };
    assert_eq!(records.fill(), OutlineFill::Rounded);
}

fn solid() -> Paint {
    Paint::solid(WorkingColor::from_srgb_u8(200, 120, 60, 255))
}

fn gradient() -> Result<Paint, DrawError> {
    let stops = GradientStops::new(
        GradientStop::new(
            UnitInterval::ZERO,
            WorkingColor::from_srgb_u8(240, 80, 40, 255),
        ),
        vec![GradientStop::new(
            UnitInterval::ONE,
            WorkingColor::from_srgb_u8(40, 120, 240, 255),
        )],
    )?;
    Ok(Paint::gradient(Arc::new(GradientSpec::new(
        GradientKind::Linear {
            start: VectorPoint::new(0.0, 0.0)?,
            end: VectorPoint::new(200.0, 200.0)?,
        },
        stops,
        GradientExtend::Clamp,
        InterpolationSpace::Oklab,
    )?)))
}

fn rounded_rect(edges: [f64; 4], radius: f64) -> Result<RoundedRect, DrawError> {
    let [left, top, right, bottom] = edges;
    Ok(RoundedRect::new(
        PixelRect::from_edges(left, top, right, bottom)?,
        CornerRadii::uniform(radius)?,
    ))
}

fn pack_scene(
    record: impl FnOnce(&mut LeafDraft) -> Result<(), DrawError>,
) -> Result<PackedSpecialized, GpuDrawError> {
    pack_specialized(256, record)
}

#[test]
fn primitives_strictly_inside_a_rounded_clips_inscribed_band_drop_the_clip()
-> Result<(), GpuDrawError> {
    let card = rounded_rect([10.0, 10.0, 210.0, 150.0], 16.0)?;
    let sharp_inside = RoundedRect::sharp(PixelRect::from_edges(30.0, 30.0, 190.0, 70.0)?);
    let rounded_inside = rounded_rect([30.0, 80.0, 100.0, 120.0], 6.0)?;
    let gradient_inside = rounded_rect([110.0, 80.0, 190.0, 120.0], 6.0)?;
    let shaded = gradient()?;
    let packed = pack_scene(|leaf| {
        leaf.clipped(card, |inside| {
            inside.fill_rounded_rect(sharp_inside, solid());
            inside.fill_rounded_rect(rounded_inside, solid());
            inside.fill_rounded_rect(gradient_inside, shaded);
        });
        Ok(())
    })?;
    assert_eq!(
        packed.groups(),
        [
            MenuGroup::Rects.group(),
            MenuGroup::AxisRounded.group(),
            MenuGroup::Rects.group(),
            MenuGroup::AxisRounded.group(),
        ]
    );
    assert!(packed.clips.len() >= 3);
    assert!(packed.clips.iter().all(|&clip| clip == [0; 4]));
    Ok(())
}

#[test]
fn primitives_touching_a_rounded_clips_corner_keep_the_clip() -> Result<(), GpuDrawError> {
    let card = rounded_rect([10.0, 10.0, 210.0, 150.0], 16.0)?;
    let culled_corner_shape = rounded_rect([10.0, 10.0, 80.0, 60.0], 4.0)?;
    let culled_corner_gradient = rounded_rect([120.0, 10.0, 210.0, 60.0], 4.0)?;
    let shaded = gradient()?;
    let promoted = pack_scene(|leaf| {
        leaf.clipped(card, |inside| {
            inside.fill_rounded_rect(culled_corner_shape, solid());
            inside.fill_rounded_rect(culled_corner_gradient, shaded.clone());
        });
        Ok(())
    })?;
    let expected = [
        MenuGroup::Rects,
        MenuGroup::AxisRounded,
        MenuGroup::Rects,
        MenuGroup::AxisRounded,
    ]
    .map(MenuGroup::group);
    assert_eq!(promoted.groups(), expected);

    let corner_shape = rounded_rect([10.0, 10.0, 80.0, 60.0], 10.0)?;
    let corner_gradient = rounded_rect([120.0, 10.0, 210.0, 60.0], 10.0)?;
    let packed = pack_scene(|leaf| {
        leaf.clipped(card, |inside| {
            inside.fill_rounded_rect(corner_shape, solid());
            inside.fill_rounded_rect(corner_gradient, shaded);
        });
        Ok(())
    })?;
    let clipped_runs: Vec<_> = packed
        .runs
        .iter()
        .filter(|(group, _)| *group == MenuGroup::Clipped.group())
        .collect();
    assert_eq!(clipped_runs.len(), 2);
    for (_, instances) in &clipped_runs {
        assert_ne!(instances.as_slice(), []);
        assert!(
            instances
                .iter()
                .all(|instance| instance.clips[1] == 1 && instance.clips[2] == 1)
        );
    }
    Ok(())
}

#[test]
fn nested_rounded_clips_strip_only_enclosing_clips_and_reuse_the_filtered_list()
-> Result<(), GpuDrawError> {
    let outer = rounded_rect([10.0, 10.0, 230.0, 190.0], 16.0)?;
    let inner = rounded_rect([40.0, 40.0, 200.0, 160.0], 12.0)?;
    let first = rounded_rect([40.0, 40.0, 100.0, 90.0], 4.0)?;
    let second = rounded_rect([130.0, 40.0, 200.0, 90.0], 4.0)?;
    let packed = pack_scene(|leaf| {
        leaf.clipped(outer, |outer_inside| {
            outer_inside.clipped(inner, |inner_inside| {
                inner_inside.fill_rounded_rect(first, solid());
                inner_inside.fill_rounded_rect(second, solid());
            });
        });
        Ok(())
    })?;
    let clipped_instances: Vec<_> = packed
        .runs
        .iter()
        .filter(|(group, _)| *group == MenuGroup::Clipped.group())
        .flat_map(|(_, instances)| instances.iter())
        .collect();
    assert_eq!(clipped_instances.len(), 2);
    assert_eq!(clipped_instances[0].clips[1], 1);
    assert_eq!(clipped_instances[1].clips[1], 1);
    assert_eq!(clipped_instances[0].clips[0], clipped_instances[1].clips[0]);
    let kept_outline_at = packed
        .word_at(clipped_instances[0].clips[0])
        .map(|word| word[0]);
    let kept_bounds = kept_outline_at
        .and_then(|at| packed.word_at(at))
        .map(bytemuck::cast::<Words, [f32; 4]>);
    assert_eq!(kept_bounds, Some([40.0, 40.0, 200.0, 160.0]));
    Ok(())
}

#[test]
fn a_primitive_flush_with_a_fractional_rounded_clip_keeps_clip_bounds_without_clip_features()
-> Result<(), GpuDrawError> {
    let card = rounded_rect([10.5, 10.0, 209.5, 150.0], 16.0)?;
    let divider = RoundedRect::sharp(PixelRect::from_edges(10.5, 50.0, 209.5, 52.0)?);
    let packed = pack_scene(|leaf| {
        leaf.clipped(card, |inside| {
            inside.fill_rounded_rect(divider, solid());
        });
        Ok(())
    })?;
    assert_eq!(packed.groups(), [MenuGroup::Rects.group()]);
    assert_eq!(packed.clips.len(), 1);
    assert_eq!(packed.clips[0][1], 0);
    assert_eq!(packed.clips[0][2], 1);
    assert_eq!(packed.bounds, [[10.5, 10.0, 209.5, 150.0]]);
    Ok(())
}

#[derive(Debug, thiserror::Error)]
enum OutlinePackTestFailure {
    #[error(transparent)]
    Draw(#[from] DrawError),
    #[error(transparent)]
    Scalar(#[from] ScalarError),
    #[error(transparent)]
    Gpu(#[from] GpuDrawError),
    #[error("glyph face ids ran out")]
    FaceIdsUsedUp,
    #[error("glyph run had no glyphs")]
    EmptyGlyphRun,
}

#[derive(Debug, thiserror::Error)]
#[error("unexpected glyph mask key {0}")]
struct UnexpectedGlyphMaskKey(u32);

impl NamesNextStep for UnexpectedGlyphMaskKey {
    fn next_step(&self) -> NextStep {
        NextStep::ReportTheFailure
    }
}

struct RectGlyphMasks {
    glyph: u32,
    width: u32,
    height: u32,
}

impl GlyphMasks for RectGlyphMasks {
    fn outline(&self, key: &GlyphMaskKey) -> Result<Option<PathData>, ErasedFailure> {
        if key.glyph != self.glyph {
            return Err(ErasedFailure::of(UnexpectedGlyphMaskKey(key.glyph)));
        }
        Ok(None)
    }

    fn rasterize(&self, key: &GlyphMaskKey) -> Result<Option<GlyphMask>, ErasedFailure> {
        if key.glyph != self.glyph {
            return Ok(None);
        }
        let extent = PixelExtent::new(self.width, self.height).map_err(ErasedFailure::of)?;
        let levels = vec![255; extent.pixel_count()];
        GlyphMask::new(0, 0, extent, GlyphMaskPixels::R8(levels))
            .map(Some)
            .map_err(ErasedFailure::of)
    }
}

fn glyph_run_of_size(
    origin_x: f64,
    origin_y: f64,
    width: u32,
    height: u32,
) -> Result<Arc<GlyphRun>, OutlinePackTestFailure> {
    let face = GlyphFaceId::next().ok_or(OutlinePackTestFailure::FaceIdsUsedUp)?;
    let size = PositiveScalar::new(f64::from(height))?;
    let glyph_id = 1;
    let glyph = PositionedGlyph {
        glyph: RunGlyph {
            face,
            glyph: glyph_id,
            size,
        },
        origin: VectorPoint::new(origin_x, origin_y)?,
        ink: PixelRect::from_origin_size(origin_x, origin_y, f64::from(width), f64::from(height))?,
    };
    GlyphRun::new(
        vec![glyph],
        GlyphPositioning::QuarterPixel,
        GlyphMaskKind::Grayscale,
        Arc::new(RectGlyphMasks {
            glyph: glyph_id,
            width,
            height,
        }),
    )?
    .map(Arc::new)
    .ok_or(OutlinePackTestFailure::EmptyGlyphRun)
}

fn glyph_run(origin_x: f64, origin_y: f64) -> Result<Arc<GlyphRun>, OutlinePackTestFailure> {
    glyph_run_of_size(origin_x, origin_y, 8, 8)
}

fn small_diamond(origin_x: f64, origin_y: f64) -> Result<Arc<PathData>, DrawError> {
    Ok(Arc::new(PathData::from_contours(vec![PathContour::new(
        vec![
            PathCommand::MoveTo(VectorPoint::new(origin_x + 8.0, origin_y + 1.0)?),
            PathCommand::LineTo(VectorPoint::new(origin_x + 15.0, origin_y + 8.0)?),
            PathCommand::LineTo(VectorPoint::new(origin_x + 8.0, origin_y + 15.0)?),
            PathCommand::LineTo(VectorPoint::new(origin_x + 1.0, origin_y + 8.0)?),
            PathCommand::Close,
        ],
    )])))
}

#[test]
fn retained_leaf_children_enclosed_in_rounded_placement_clip_strip_clips_while_corner_children_keep_them()
-> Result<(), OutlinePackTestFailure> {
    let card = rounded_rect([10.0, 10.0, 480.0, 480.0], 24.0)?;
    let enclosed_pill = rounded_rect([40.0, 40.0, 120.0, 72.0], 10.0)?;
    let enclosed_band_outer = rounded_rect([130.0, 40.0, 200.0, 90.0], 12.0)?;
    let enclosed_band_inner = rounded_rect([136.0, 46.0, 194.0, 84.0], 6.0)?;
    let enclosed_gradient_pill = rounded_rect([40.0, 80.0, 120.0, 112.0], 10.0)?;
    let enclosed_shadow = RoundedShadow {
        caster: rounded_rect([200.0, 200.0, 240.0, 230.0], 8.0)?,
        sigma: PositiveScalar::new(24.0)?,
        color: WorkingColor::from_srgb_u8(0, 0, 0, 140),
        interior: ShadowInterior::Cut,
    };
    let enclosed_glyphs = glyph_run(44.0, 124.0)?;
    let enclosed_icon = small_diamond(64.0, 120.0)?;
    let shaded = gradient()?;
    let enclosed_leaf = RetainedLeaf::record(|recorded| {
        recorded.fill_rounded_rect(enclosed_pill, solid());
        recorded.fill_band(enclosed_band_outer, enclosed_band_inner, solid());
        recorded.fill_rounded_rect(enclosed_gradient_pill, shaded.clone());
        recorded.draw_glyphs(enclosed_glyphs, solid());
        recorded.fill_path(enclosed_icon, FillRule::NonZero, solid());
        recorded.rounded_shadow(enclosed_shadow);
    })?;
    let enclosed_packed = pack_specialized(512, |draft| {
        draft.clipped(card, |inside| {
            inside.place_retained(&enclosed_leaf);
        });
        Ok(())
    })?;
    assert!(enclosed_packed.groups().iter().all(
        |group| *group == MenuGroup::Rects.group() || *group == MenuGroup::AxisRounded.group()
    ));
    let enclosed_shapes: Vec<u32> = enclosed_packed
        .runs
        .iter()
        .flat_map(|run| run.1.iter().map(|instance| instance.shape[0]))
        .collect();
    assert!(enclosed_shapes.contains(&ShapeKind::AxisRoundedRect.code()));
    assert!(enclosed_shapes.contains(&ShapeKind::AxisBand.code()));
    assert!(enclosed_shapes.contains(&ShapeKind::AxisCutout.code()));
    assert!(enclosed_shapes.contains(&ShapeKind::Glyph.code()));

    let corner_pill = rounded_rect([10.0, 10.0, 70.0, 50.0], 8.0)?;
    let corner_gradient = rounded_rect([420.0, 10.0, 480.0, 50.0], 8.0)?;
    let corner_glyphs = glyph_run(12.0, 12.0)?;
    let corner_icon = small_diamond(10.0, 10.0)?;
    let corner_leaf = RetainedLeaf::record(|recorded| {
        recorded.fill_rounded_rect(corner_pill, solid());
        recorded.fill_rounded_rect(corner_gradient, shaded);
        recorded.draw_glyphs(corner_glyphs, solid());
        recorded.fill_path(corner_icon, FillRule::NonZero, solid());
    })?;
    let corner_packed = pack_specialized(512, |draft| {
        draft.clipped(card, |inside| {
            inside.place_retained(&corner_leaf);
        });
        Ok(())
    })?;
    assert_eq!(
        corner_packed
            .groups()
            .iter()
            .filter(|group| **group == MenuGroup::Clipped.group())
            .count(),
        3
    );
    assert!(corner_packed.groups().contains(&MenuGroup::Paths.group()));
    assert!(
        corner_packed
            .runs
            .iter()
            .flat_map(|run| run.1.iter())
            .all(|instance| instance.shape[0] != ShapeKind::AxisRoundedRect.code())
    );

    let outside_cutout = Clip {
        shape: ClipShape::RoundedRect(rounded_rect([100.0, 100.0, 140.0, 140.0], 8.0)?),
        side: ClipSide::Outside,
    };
    let cutout_leaf = RetainedLeaf::record(|recorded| {
        recorded.fill_rounded_rect(enclosed_pill, solid());
    })?;
    let cutout_packed = pack_scene(|draft| {
        draft.clipped(outside_cutout, |inside| {
            inside.place_retained(&cutout_leaf);
        });
        Ok(())
    })?;
    assert_eq!(cutout_packed.groups(), [MenuGroup::Clipped.group()]);
    Ok(())
}

#[test]
fn backdrop_blur_and_composite_strictly_inside_a_rounded_clips_inscribed_band_drop_the_clip()
-> Result<(), GpuDrawError> {
    let card = rounded_rect([10.0, 10.0, 240.0, 240.0], 16.0)?;
    let inside_blur = BackdropBlur {
        region: rounded_rect([40.0, 40.0, 120.0, 120.0], 8.0)?,
        sigma: PositiveScalar::new(2.0)?,
        edge_mode: BlurEdgeMode::Clamp,
        tint: None,
    };
    let corner_blur = BackdropBlur {
        region: rounded_rect([10.0, 10.0, 60.0, 60.0], 8.0)?,
        sigma: PositiveScalar::new(2.0)?,
        edge_mode: BlurEdgeMode::Clamp,
        tint: None,
    };
    let inside_group_rect = RoundedRect::sharp(PixelRect::from_edges(130.0, 130.0, 200.0, 200.0)?);
    let corner_group_rect = RoundedRect::sharp(PixelRect::from_edges(190.0, 10.0, 240.0, 60.0)?);
    let faded = Group::with_opacity(UnitInterval::new(0.5)?);
    let packed = pack_scene(|leaf| {
        leaf.clipped(card, |inside| {
            inside.backdrop_blur(inside_blur);
            inside.backdrop_blur(corner_blur);
            inside.grouped(faded.clone(), |group| {
                group.fill_rounded_rect(inside_group_rect, solid());
            });
            inside.grouped(faded, |group| {
                group.fill_rounded_rect(corner_group_rect, solid());
            });
        });
        Ok(())
    })?;
    assert_eq!(
        packed.backdrop_groups,
        [MenuGroup::Curves.group(), MenuGroup::Clipped.group()]
    );
    assert_eq!(
        packed.composite_groups,
        [MenuGroup::Rects.group(), MenuGroup::Clipped.group()]
    );
    Ok(())
}

#[test]
fn stripping_an_enclosing_inside_clip_preserves_a_nested_outside_clip_and_its_cutout_hole()
-> Result<(), GpuDrawError> {
    let outer_card = rounded_rect([10.0, 10.0, 250.0, 250.0], 16.0)?;
    let inner_cutout = Clip {
        shape: ClipShape::RoundedRect(rounded_rect([80.0, 80.0, 180.0, 180.0], 8.0)?),
        side: ClipSide::Outside,
    };
    let rect_inside_outer = RoundedRect::sharp(PixelRect::from_edges(40.0, 40.0, 220.0, 220.0)?);
    let packed = pack_scene(|leaf| {
        leaf.clipped(outer_card, |outer_inside| {
            outer_inside.clipped(inner_cutout, |around_hole| {
                around_hole.fill_rounded_rect(rect_inside_outer, solid());
            });
        });
        Ok(())
    })?;
    assert_eq!(packed.groups(), [MenuGroup::Clipped.group()]);
    assert_eq!(packed.instance_order_len, 4);
    assert_eq!(packed.clips.len(), 4);
    for words in &packed.clips {
        assert_eq!(words[1], 0);
        assert_eq!(words[2], 1);
        assert_eq!(packed.word_at(words[3]).map(|header| header[0]), Some(1));
    }
    Ok(())
}
