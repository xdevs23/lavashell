// SPDX-License-Identifier: GPL-3.0-only
use crate::error::GpuDrawError;
use crate::packing::test_support::{NoExternalImages, SurfacePacker, pack_specialized};
use crate::steps::{ImageTexture, Shading, Step};
use lavashell_draw::{
    AtlasFormat, CornerRadii, DrawError, FillRule, FiniteScalar, FramePlanner, FrameSession,
    GradientExtend, GradientKind, GradientSpec, GradientStop, GradientStops, InterpolationSpace,
    LeafDraft, OutputColorSpace, Paint, PathCommand, PathContour, PathData, PixelExtent, PixelRect,
    PositiveScalar, RampEncoding, RampMaskKey, RetainedLeaf, RoundedRect, SweepDirection,
    UnitInterval, VectorPoint, WorkingColor,
};
use lavashell_draw_shaders::shader_codes::{BrushKind, GradientGeometry, ShaderCode};
use lavashell_draw_shaders::{Brushing, MenuGroup, Partition};
use std::sync::Arc;

fn point(x: f64, y: f64) -> Result<VectorPoint, DrawError> {
    Ok(VectorPoint::new(x, y)?)
}

fn smooth_stops() -> Result<GradientStops, DrawError> {
    GradientStops::new(
        GradientStop::new(
            UnitInterval::ZERO,
            WorkingColor::from_srgb_u8(240, 80, 30, 255),
        ),
        vec![GradientStop::new(
            UnitInterval::ONE,
            WorkingColor::from_srgb_u8(30, 140, 250, 255),
        )],
    )
}

#[test]
fn smooth_linear_and_radial_gradients_share_one_ramp_tile_and_route_to_rects()
-> Result<(), GpuDrawError> {
    let stops = smooth_stops()?;
    let linear = Paint::gradient(Arc::new(GradientSpec::new(
        GradientKind::Linear {
            start: point(0.0, 0.0)?,
            end: point(160.0, 80.0)?,
        },
        stops.clone(),
        GradientExtend::Clamp,
        InterpolationSpace::Oklab,
    )?));
    let radial = Paint::gradient(Arc::new(GradientSpec::new(
        GradientKind::Radial {
            center: point(300.0, 120.0)?,
            radius: PositiveScalar::new(90.0)?,
        },
        stops,
        GradientExtend::Mirror,
        InterpolationSpace::Oklab,
    )?));
    let first = RoundedRect::new(
        PixelRect::from_edges(10.0, 10.0, 180.0, 120.0)?,
        CornerRadii::uniform(12.0)?,
    );
    let second = RoundedRect::new(
        PixelRect::from_edges(220.0, 40.0, 380.0, 200.0)?,
        CornerRadii::uniform(20.0)?,
    );
    let packed = pack_specialized(512, |leaf| {
        leaf.fill_rounded_rect(first, linear);
        leaf.fill_rounded_rect(second, radial);
        Ok(())
    })?;
    assert_eq!(packed.groups(), [MenuGroup::Rects.group()]);
    assert_eq!(packed.mask_upload_formats, [AtlasFormat::Rgba16F]);
    assert_eq!(packed.runs[0].1.len(), 2);
    assert_eq!(packed.runs[0].1[0].paint[0], BrushKind::Ramp.code());
    assert_eq!(
        packed.runs[0].1[0].paint[1],
        GradientGeometry::Linear.code()
    );
    assert_eq!(packed.runs[0].1[1].paint[0], BrushKind::Ramp.code());
    assert_eq!(
        packed.runs[0].1[1].paint[1],
        GradientGeometry::Radial.code()
    );
    assert_eq!(packed.runs[0].1[0].color, packed.runs[0].1[1].color);
    Ok(())
}

#[test]
fn hard_stop_and_sweep_gradients_fall_back_to_analytical_rect_gradients() -> Result<(), GpuDrawError>
{
    let mid = UnitInterval::new(0.5)?;
    let hard_stops = GradientStops::new(
        GradientStop::new(
            UnitInterval::ZERO,
            WorkingColor::from_srgb_u8(255, 0, 0, 255),
        ),
        vec![
            GradientStop::new(mid, WorkingColor::from_srgb_u8(255, 0, 0, 255)),
            GradientStop::new(mid, WorkingColor::from_srgb_u8(0, 0, 255, 255)),
            GradientStop::new(
                UnitInterval::ONE,
                WorkingColor::from_srgb_u8(0, 0, 255, 255),
            ),
        ],
    )?;
    let hard = Paint::gradient(Arc::new(GradientSpec::new(
        GradientKind::Linear {
            start: point(0.0, 0.0)?,
            end: point(160.0, 0.0)?,
        },
        hard_stops,
        GradientExtend::Clamp,
        InterpolationSpace::LinearRec2020,
    )?));
    let sweep = Paint::gradient(Arc::new(GradientSpec::new(
        GradientKind::Sweep {
            center: point(300.0, 120.0)?,
            start_angle: FiniteScalar::new(0.0)?,
            span: PositiveScalar::new(std::f64::consts::TAU)?,
            direction: SweepDirection::Clockwise,
        },
        smooth_stops()?,
        GradientExtend::Clamp,
        InterpolationSpace::Oklab,
    )?));
    let first = RoundedRect::sharp(PixelRect::from_edges(10.0, 10.0, 180.0, 120.0)?);
    let second = RoundedRect::sharp(PixelRect::from_edges(220.0, 40.0, 380.0, 200.0)?);
    let packed = pack_specialized(512, |leaf| {
        leaf.fill_rounded_rect(first, hard);
        leaf.fill_rounded_rect(second, sweep);
        Ok(())
    })?;
    assert_eq!(packed.groups(), [MenuGroup::RectGradients.group()]);
    assert_eq!(packed.mask_upload_formats, Vec::new());
    assert!(
        packed.runs[0]
            .1
            .iter()
            .all(|instance| instance.paint[0] == BrushKind::Gradient.code())
    );
    Ok(())
}

fn pack_frame(
    packer: &mut SurfacePacker,
    record: impl FnOnce(&mut LeafDraft),
) -> Result<Vec<AtlasFormat>, GpuDrawError> {
    let mut session = FrameSession::default();
    let mut draft = session.begin(PixelExtent::new(512, 512)?);
    draft.draw(record);
    let plan = FramePlanner::default().plan(draft.finish_borrowed())?;
    packer.pack_plan(
        &plan,
        &NoExternalImages,
        OutputColorSpace::SrgbRgba8.headroom(),
        true,
    )?;
    Ok(packer
        .frame
        .mask_uploads
        .iter()
        .map(|upload| upload.slot.format)
        .collect())
}

#[test]
fn retained_leaf_with_ramp_gradient_reuses_cached_ramp_and_repacks_after_eviction()
-> Result<(), GpuDrawError> {
    let paint = Paint::gradient(Arc::new(GradientSpec::new(
        GradientKind::Linear {
            start: point(0.0, 0.0)?,
            end: point(120.0, 0.0)?,
        },
        smooth_stops()?,
        GradientExtend::Clamp,
        InterpolationSpace::Srgb,
    )?));
    let card = RoundedRect::new(
        PixelRect::from_edges(10.0, 10.0, 130.0, 90.0)?,
        CornerRadii::uniform(12.0)?,
    );
    let leaf = RetainedLeaf::record(|recorded| {
        recorded.fill_rounded_rect(card, paint);
    })?;
    let mut packer = SurfacePacker::with_partition(512, Partition::specialized())?;

    let first_uploads = pack_frame(&mut packer, |draft| draft.place_retained(&leaf))?;
    assert_eq!(first_uploads, [AtlasFormat::Rgba16F]);

    let second_uploads = pack_frame(&mut packer, |draft| draft.place_retained(&leaf))?;
    assert_eq!(second_uploads, Vec::new());

    assert_eq!(pack_frame(&mut packer, |_draft| {})?, Vec::new());
    assert_eq!(pack_frame(&mut packer, |_draft| {})?, Vec::new());
    assert_eq!(packer.atlas.page_count(AtlasFormat::Rgba16F), 0);

    let after_eviction = pack_frame(&mut packer, |draft| draft.place_retained(&leaf))?;
    assert_eq!(after_eviction, [AtlasFormat::Rgba16F]);
    Ok(())
}

#[test]
fn cached_path_mask_with_smooth_gradient_routes_to_rects_with_glyph_image_brushing()
-> Result<(), GpuDrawError> {
    let diamond = Arc::new(PathData::from_contours(vec![PathContour::new(vec![
        PathCommand::MoveTo(point(24.0, 4.0)?),
        PathCommand::LineTo(point(44.0, 24.0)?),
        PathCommand::LineTo(point(24.0, 44.0)?),
        PathCommand::LineTo(point(4.0, 24.0)?),
        PathCommand::Close,
    ])]));
    let paint = Paint::gradient(Arc::new(GradientSpec::new(
        GradientKind::Linear {
            start: point(4.0, 4.0)?,
            end: point(44.0, 44.0)?,
        },
        smooth_stops()?,
        GradientExtend::Clamp,
        InterpolationSpace::Oklab,
    )?));
    let mut packer = SurfacePacker::with_partition(512, Partition::specialized())?;
    let uploads = pack_frame(&mut packer, |draft| {
        draft.fill_path(diamond, FillRule::NonZero, paint);
    })?;
    assert_eq!(uploads, [AtlasFormat::R16F, AtlasFormat::Rgba16F]);
    let runs: Vec<_> = packer.frame.steps.iter().flat_map(Step::runs).collect();
    assert_eq!(runs.len(), 1);
    assert_eq!(
        runs[0].shading,
        Shading::Built(Brushing::GlyphRamp, MenuGroup::Rects.group())
    );
    assert!(runs[0].mask.is_some());
    assert!(matches!(runs[0].image, Some(ImageTexture::Atlas(_))));
    Ok(())
}

#[test]
fn rejected_ramp_is_cached_across_frames_and_forgotten_when_unused() -> Result<(), GpuDrawError> {
    let kinked_stops = GradientStops::new(
        GradientStop::new(
            UnitInterval::ZERO,
            WorkingColor::from_srgb_u8(235, 70, 45, 255),
        ),
        vec![
            GradientStop::new(
                UnitInterval::new(0.45)?,
                WorkingColor::from_srgb_u8(245, 210, 60, 200),
            ),
            GradientStop::new(
                UnitInterval::ONE,
                WorkingColor::from_srgb_u8(40, 125, 240, 255),
            ),
        ],
    )?;
    let Some(key) = RampMaskKey::of_encoding(
        &kinked_stops,
        InterpolationSpace::Srgb,
        RampEncoding::LinearRec2020F16,
    ) else {
        return Err(DrawError::GeometryOverflow.into());
    };
    let paint = Paint::gradient(Arc::new(GradientSpec::new(
        GradientKind::Linear {
            start: point(0.0, 0.0)?,
            end: point(160.0, 0.0)?,
        },
        kinked_stops,
        GradientExtend::Clamp,
        InterpolationSpace::Srgb,
    )?));
    let rect = RoundedRect::sharp(PixelRect::from_edges(10.0, 10.0, 170.0, 90.0)?);
    let mut packer = SurfacePacker::with_partition(512, Partition::specialized())?;

    let first_uploads = pack_frame(&mut packer, |draft| {
        draft.fill_rounded_rect(rect, paint.clone());
    })?;
    assert_eq!(first_uploads, Vec::new());
    let first_runs: Vec<_> = packer.frame.steps.iter().flat_map(Step::runs).collect();
    assert_eq!(
        first_runs[0].shading,
        Shading::Built(Brushing::Shape, MenuGroup::RectGradients.group())
    );
    assert!(packer.frame.rejected_ramps.get(&key).is_some());

    let second_uploads = pack_frame(&mut packer, |draft| {
        draft.fill_rounded_rect(rect, paint);
    })?;
    assert_eq!(second_uploads, Vec::new());
    assert!(packer.frame.rejected_ramps.get(&key).is_some());

    assert_eq!(pack_frame(&mut packer, |_draft| {})?, Vec::new());
    assert_eq!(pack_frame(&mut packer, |_draft| {})?, Vec::new());
    assert!(packer.frame.rejected_ramps.get(&key).is_none());
    Ok(())
}
