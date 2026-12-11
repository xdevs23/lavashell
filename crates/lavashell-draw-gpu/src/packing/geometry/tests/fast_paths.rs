// SPDX-License-Identifier: GPL-3.0-only
use super::*;

#[test]
fn analytical_gradient_under_curved_clip_routes_to_rect_gradients_and_clipped_gradients()
-> Result<(), GpuDrawError> {
    let card_rect = PixelRect::from_edges(20.0, 20.0, 220.0, 140.0)?;
    let larger_card = RoundedRect::new(card_rect, CornerRadii::uniform(16.0)?);
    let smaller_clip = RoundedRect::new(card_rect, CornerRadii::uniform(4.0)?);
    let card = RoundedRect::new(card_rect, CornerRadii::uniform(12.0)?);
    let outer_clip = RoundedRect::new(card_rect, CornerRadii::uniform(20.0)?);
    let mid = UnitInterval::new(0.5)?;
    let red = WorkingColor::from_srgb_u8(250, 90, 40, 255);
    let blue = WorkingColor::from_srgb_u8(40, 120, 240, 255);
    let hard_stops = GradientStops::new(
        GradientStop::new(UnitInterval::ZERO, red),
        vec![
            GradientStop::new(mid, red),
            GradientStop::new(mid, blue),
            GradientStop::new(UnitInterval::ONE, blue),
        ],
    )?;
    let paint = Paint::gradient(Arc::new(GradientSpec::new(
        GradientKind::Linear {
            start: VectorPoint::new(0.0, 0.0)?,
            end: VectorPoint::new(512.0, 512.0)?,
        },
        hard_stops,
        GradientExtend::Clamp,
        InterpolationSpace::Oklab,
    )?));
    let promoted = pack_specialized(512, |leaf| {
        leaf.clipped(smaller_clip, |inside| {
            inside.fill_rounded_rect(larger_card, paint.clone());
        });
        Ok(())
    })?;
    assert_eq!(
        promoted.groups(),
        [
            MenuGroup::RectGradients.group(),
            MenuGroup::Gradients.group(),
        ]
    );
    let clipped = pack_specialized(512, |leaf| {
        leaf.clipped(outer_clip, |inside| {
            inside.fill_rounded_rect(card, paint);
        });
        Ok(())
    })?;
    assert_eq!(
        clipped.groups(),
        [
            MenuGroup::RectGradients.group(),
            MenuGroup::Gradients.group(),
            MenuGroup::ClippedGradients.group(),
        ]
    );
    Ok(())
}

#[test]
fn integer_and_split_interior_rects_set_the_full_pixel_shape_flag() -> Result<(), GpuDrawError> {
    let integer = RoundedRect::sharp(PixelRect::from_edges(10.0, 20.0, 90.0, 80.0)?);
    let fractional = RoundedRect::sharp(PixelRect::from_edges(10.5, 20.0, 90.0, 80.0)?);
    let paint = Paint::solid(WorkingColor::from_srgb_u8(80, 140, 220, 255));
    let packed_integer = pack_specialized(128, |leaf| {
        leaf.fill_rounded_rect(integer, paint.clone());
        Ok(())
    })?;
    assert_eq!(packed_integer.runs.len(), 1);
    assert_eq!(packed_integer.runs[0].1[0].shape[0], ShapeKind::Rect.code());
    assert_eq!(packed_integer.runs[0].1[0].shape[2], 1);

    let packed_fractional = pack_specialized(128, |leaf| {
        leaf.fill_rounded_rect(fractional, paint.clone());
        Ok(())
    })?;
    assert_eq!(packed_fractional.runs.len(), 1);
    assert_eq!(
        packed_fractional.runs[0].1[0].shape[0],
        ShapeKind::Rect.code()
    );
    assert_eq!(packed_fractional.runs[0].1[0].shape[2], 0);

    let card_rect = PixelRect::from_edges(16.0, 16.0, 112.0, 96.0)?;
    let card = RoundedRect::new(card_rect, CornerRadii::uniform(12.0)?);
    let outer_clip = RoundedRect::new(card_rect, CornerRadii::uniform(4.0)?);
    let clipped = pack_specialized(128, |leaf| {
        leaf.clipped(outer_clip, |inside| {
            inside.fill_rounded_rect(card, paint);
        });
        Ok(())
    })?;
    assert_eq!(clipped.runs[0].1[0].shape[0], ShapeKind::Rect.code());
    assert_eq!(clipped.runs[0].1[0].shape[2], 1);
    Ok(())
}

#[test]
fn geometry_after_backdrop_folds_into_backdrop_step_only_when_timing_labels_match()
-> Result<(), GpuDrawError> {
    use crate::packing::test_support::{NoExternalImages, SurfacePacker};
    use crate::steps::GeometryRun;
    use lavashell_draw::{BackdropBlur, BlurEdgeMode, PixelRange, TimingLabel};

    let extent = PixelExtent::new(400, 1000)?;
    let background = RoundedRect::sharp(PixelRect::from_edges(0.0, 0.0, 400.0, 1000.0)?);
    let top_header = RoundedRect::sharp(PixelRect::from_edges(0.0, 0.0, 400.0, 120.0)?);
    let header_foreground = RoundedRect::sharp(PixelRect::from_edges(20.0, 20.0, 120.0, 80.0)?);
    let dock_shadow = RoundedShadow {
        caster: RoundedRect::sharp(PixelRect::from_edges(20.0, 860.0, 380.0, 980.0)?),
        sigma: PositiveScalar::new(8.0)?,
        color: WorkingColor::from_srgb_u8(0, 0, 0, 140),
        interior: ShadowInterior::Cut,
    };
    let bottom_dock = RoundedRect::sharp(PixelRect::from_edges(20.0, 860.0, 380.0, 980.0)?);
    let dock_foreground = RoundedRect::sharp(PixelRect::from_edges(60.0, 880.0, 140.0, 940.0)?);
    let sigma = PositiveScalar::new(6.0)?;
    let paint = Paint::solid(WorkingColor::from_srgb_u8(200, 210, 230, 255));

    let mut session = FrameSession::default();
    let mut draft = session.begin(extent);
    draft.draw(|leaf| {
        leaf.fill_rounded_rect(background, paint.clone());
        leaf.backdrop_blur(BackdropBlur {
            region: top_header,
            sigma,
            edge_mode: BlurEdgeMode::Clamp,
            tint: None,
        });
        leaf.fill_rounded_rect(header_foreground, paint.clone());
        leaf.rounded_shadow(dock_shadow);
        leaf.backdrop_blur(BackdropBlur {
            region: bottom_dock,
            sigma,
            edge_mode: BlurEdgeMode::Clamp,
            tint: None,
        });
        leaf.fill_rounded_rect(dock_foreground, paint.clone());
    });
    let plan = FramePlanner::default().plan(draft.finish_borrowed())?;
    let mut packer = SurfacePacker::new(1000)?;
    packer.pack_plan(
        &plan,
        &NoExternalImages,
        OutputColorSpace::SrgbRgba8.headroom(),
        true,
    )?;
    assert_eq!(packer.frame.steps.len(), 2);
    assert!(matches!(packer.frame.steps[0], Step::Geometry { .. }));
    assert!(matches!(
        &packer.frame.steps[1],
        Step::Backdrop { blurs, following, .. } if blurs.count() == 2 && !following.is_empty()
    ));

    let mut timed_session = FrameSession::default();
    let mut timed_draft = timed_session.begin(extent);
    let blur_label = TimingLabel::numbered(1);
    let foreground_label = TimingLabel::numbered(2);
    timed_draft.draw(|leaf| {
        leaf.fill_rounded_rect(background, paint.clone());
        leaf.timed(blur_label, |timed| {
            timed.backdrop_blur(BackdropBlur {
                region: top_header,
                sigma,
                edge_mode: BlurEdgeMode::Clamp,
                tint: None,
            });
        });
        leaf.timed(foreground_label, |timed| {
            timed.fill_rounded_rect(header_foreground, paint);
        });
    });
    let timed_plan = FramePlanner::default().plan(timed_draft.finish_borrowed())?;
    let mut timed_packer = SurfacePacker::new(1000)?;
    timed_packer.pack_plan(
        &timed_plan,
        &NoExternalImages,
        OutputColorSpace::SrgbRgba8.headroom(),
        true,
    )?;
    assert_eq!(timed_packer.frame.steps.len(), 3);
    assert!(matches!(
        &timed_packer.frame.steps[1],
        Step::Backdrop { following, .. } if following.is_empty()
    ));
    assert!(matches!(
        &timed_packer.frame.steps[2],
        Step::Geometry { runs, .. }
            if matches!(
                runs.as_slice(),
                [GeometryRun::Draw(draw)]
                    if draw.scissor
                        == PixelRange {
                            columns: 20..120,
                            rows: 20..80,
                        }
            )
    ));
    Ok(())
}
