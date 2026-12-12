// SPDX-License-Identifier: GPL-3.0-only
use super::pack_support::{NoExternals, NoPrograms, TestAtlasHost, mask_staging};
use super::{
    PARITY_SPACE, VulkanTestFailure, draw_planned, parity_with_reference, record, rect,
    reference_frame, rounded, with_test_device,
};
use lavashell_draw::{
    AffineTransform, BackdropBlur, BlurEdgeMode, DrawError, FillRule, FramePlanner, FrameSession,
    FramesInFlight, GlyphAtlas, Group, Paint, PathCommand, PathContour, PathData, PixelExtent,
    PositiveScalar, RoundedRect, Stroke, StrokeCap, StrokeJoin, UnitInterval, VectorPoint,
    WorkingColor, WorkingImage,
};
use lavashell_draw_gpu::{
    FrameData, FrameShading, InstanceSpace, PathTileCache, PieceRouting, RootInputs, RootStart,
    Step, SurfacePacking, WorkingSpace,
};
use lavashell_draw_shaders::{BlurStep, DualSource, Partition};
use lavashell_draw_vulkan::VulkanDrawError;
use lavashell_test_draw_gpu::StandInSampling;
use lavashell_test_draw_reference::ReferencePrecision;
use std::sync::Arc;

fn icon_path() -> Result<Arc<PathData>, DrawError> {
    let p = |x: f64, y: f64| VectorPoint::new(x, y);
    Ok(Arc::new(PathData::from_contours(vec![PathContour::new(
        vec![
            PathCommand::MoveTo(p(12.0, 2.0)?),
            PathCommand::LineTo(p(22.0, 12.0)?),
            PathCommand::LineTo(p(12.0, 22.0)?),
            PathCommand::LineTo(p(2.0, 12.0)?),
            PathCommand::Close,
        ],
    )])))
}

fn icon_stroke() -> Result<Stroke, DrawError> {
    Ok(Stroke {
        width: PositiveScalar::new(2.5)?,
        join: StrokeJoin::Round,
        cap: StrokeCap::Round,
    })
}

fn assert_rotated_working_parity(
    label: &str,
    extent: PixelExtent,
    actual: &WorkingImage,
    expected: &WorkingImage,
) {
    let mut max_linear_diff = 0.0_f64;
    let mut sum_linear_diff = 0.0_f64;
    let mut drawn_mass = 0.0_f64;
    let mut reference_mass = 0.0_f64;
    let mut drawn_moment = [0.0_f64; 2];
    let mut reference_moment = [0.0_f64; 2];
    let background = actual.pixel(0, 0).channels();
    for (x, y) in extent.pixels() {
        let drawn = actual.pixel(x, y).channels();
        let reference = expected.pixel(x, y).channels();
        let diff = drawn
            .into_iter()
            .zip(reference)
            .map(|(a, b)| (a - b).abs())
            .fold(0.0_f64, f64::max);
        max_linear_diff = max_linear_diff.max(diff);
        sum_linear_diff += diff;
        let drawn_weight = (drawn[0] - background[0])
            .abs()
            .max((drawn[1] - background[1]).abs())
            .max((drawn[2] - background[2]).abs());
        let reference_weight = (reference[0] - background[0])
            .abs()
            .max((reference[1] - background[1]).abs())
            .max((reference[2] - background[2]).abs());
        drawn_mass += drawn_weight;
        reference_mass += reference_weight;
        let point = [f64::from(x), f64::from(y)];
        drawn_moment[0] += point[0] * drawn_weight;
        drawn_moment[1] += point[1] * drawn_weight;
        reference_moment[0] += point[0] * reference_weight;
        reference_moment[1] += point[1] * reference_weight;
    }
    let mean_linear_diff = sum_linear_diff / f64::from(extent.width() * extent.height());
    let centroid_shift = [
        (drawn_moment[0] / drawn_mass - reference_moment[0] / reference_mass).abs(),
        (drawn_moment[1] / drawn_mass - reference_moment[1] / reference_mass).abs(),
    ];
    let mass_rel_diff = (drawn_mass - reference_mass).abs() / reference_mass;
    assert!(
        centroid_shift[0] < 0.05
            && centroid_shift[1] < 0.05
            && mass_rel_diff < 0.01
            && mean_linear_diff < 0.003
            && max_linear_diff < 0.25,
        "{label}: max_linear={max_linear_diff:.4}, mean_linear={mean_linear_diff:.5}, \
         centroid=({:.4}, {:.4}), mass_rel={mass_rel_diff:.5}",
        centroid_shift[0],
        centroid_shift[1],
    );
}

#[test]
fn rotated_and_reflected_paths_reuse_atlas_masks_and_match_reference()
-> Result<(), VulkanTestFailure> {
    let icon = icon_path()?;
    let stroke = icon_stroke()?;
    let fill_paint = Paint::solid(WorkingColor::from_srgb_u8(230, 130, 60, 255));
    let stroke_paint = Paint::solid(WorkingColor::from_srgb_u8(80, 200, 240, 255));
    let extent = PixelExtent::new(160, 96)?;
    let partition = Partition::specialized();
    let mut atlas = GlyphAtlas::new(&TestAtlasHost);
    let mut space = InstanceSpace::new(());
    let mut path_tiles = PathTileCache::default();
    let mut frame = FrameData::<StandInSampling>::new(mask_staging()?);
    let mut planner = FramePlanner::default();
    let mut session = FrameSession::default();

    let cases = [
        ("unrotated", 0.0, [2.0, 2.0], 2),
        ("rotated 0.37", 0.37, [2.0, 2.0], 2),
        ("rotated 1.2", 1.2, [2.0, 2.0], 0),
        ("rotated 2.5", 2.5, [2.0, 2.0], 0),
        ("reflected 0.65", 0.65, [-2.0, 2.0], 0),
    ];
    for (index, (label, angle, [scale_x, scale_y], expected_uploads)) in
        cases.into_iter().enumerate()
    {
        let filled_at = AffineTransform::translation(44.0, 48.0)?
            .concat(AffineTransform::rotation(angle)?)?
            .concat(AffineTransform::scale(scale_x, scale_y)?)?
            .concat(AffineTransform::translation(-12.0, -12.0)?)?;
        let stroked_at = AffineTransform::translation(116.0, 48.0)?
            .concat(AffineTransform::rotation(angle)?)?
            .concat(AffineTransform::scale(scale_x, scale_y)?)?
            .concat(AffineTransform::translation(-12.0, -12.0)?)?;
        let scene = record(&mut session, extent, |draft| {
            draft.draw(|leaf| {
                leaf.transformed(filled_at, |inside| {
                    inside.fill_path(Arc::clone(&icon), FillRule::NonZero, fill_paint.clone());
                });
                leaf.transformed(stroked_at, |inside| {
                    inside.stroke_path(Arc::clone(&icon), stroke, stroke_paint.clone());
                });
            });
        });
        let plan = planner.plan(scene)?;
        frame
            .pack_in_space(
                &plan,
                FrameShading {
                    dual_source: DualSource::Supported,
                    programs: &NoPrograms,
                    routing: PieceRouting {
                        partition: &partition,
                        workload: None,
                    },
                },
                RootInputs {
                    external: &NoExternals,
                    start: RootStart::Planned,
                    output_headroom: PARITY_SPACE.headroom(),
                },
                SurfacePacking {
                    atlas: &mut atlas,
                    space: &mut space,
                    path_tiles: &mut path_tiles,
                },
                FramesInFlight::default(),
                WorkingSpace::LinearRec2020,
            )
            .map_err(VulkanDrawError::from)?;
        assert_eq!(
            frame.mask_uploads.len(),
            expected_uploads,
            "{label}: unexpected atlas mask uploads"
        );

        let (executed, drawn) =
            with_test_device(|device| draw_planned(device, scene, PARITY_SPACE))?;
        assert_eq!(executed.metrics().primitive_count, 2);
        if index == 0 {
            parity_with_reference(scene)?.assert_within_bounds(label);
        } else {
            let reference = reference_frame(ReferencePrecision::ExactF64, scene, PARITY_SPACE)?;
            assert_rotated_working_parity(label, extent, &drawn.working, &reference.working);
        }
    }
    Ok(())
}

#[test]
fn folded_half_scale_upsample_blurs_emit_fewer_passes_and_match_reference()
-> Result<(), VulkanTestFailure> {
    let extent = PixelExtent::new(160, 128)?;
    let clamp_frost = BackdropBlur {
        region: rounded([8.0, 8.0, 72.0, 64.0], 10.0)?,
        sigma: PositiveScalar::new(6.0)?,
        edge_mode: BlurEdgeMode::Clamp,
        tint: Some(WorkingColor::from_srgb_u8(255, 255, 255, 48)),
    };
    let decal_frost = BackdropBlur {
        region: rounded([84.0, 8.0, 152.0, 64.0], 8.0)?,
        sigma: PositiveScalar::new(6.0)?,
        edge_mode: BlurEdgeMode::Decal,
        tint: None,
    };
    let blurred_group = Group {
        blur: Some(PositiveScalar::new(5.0)?),
        ..Group::with_opacity(UnitInterval::ONE)
    };
    let left_panel = RoundedRect::sharp(rect(0.0, 0.0, 80.0, 128.0)?);
    let right_panel = RoundedRect::sharp(rect(80.0, 0.0, 160.0, 128.0)?);
    let glow_bar = rounded([24.0, 76.0, 136.0, 118.0], 8.0)?;
    let mut session = FrameSession::default();
    let scene = record(&mut session, extent, |draft| {
        draft.draw(|leaf| {
            leaf.fill_rounded_rect(
                left_panel,
                Paint::solid(WorkingColor::from_srgb_u8(220, 70, 50, 255)),
            );
            leaf.fill_rounded_rect(
                right_panel,
                Paint::solid(WorkingColor::from_srgb_u8(45, 130, 220, 255)),
            );
            leaf.backdrop_blur(clamp_frost);
            leaf.backdrop_blur(decal_frost);
            leaf.grouped(blurred_group, |group| {
                group.fill_rounded_rect(
                    glow_bar,
                    Paint::solid(WorkingColor::from_srgb_u8(240, 210, 60, 220)),
                );
            });
        });
    });

    let plan = FramePlanner::default().plan(scene)?;
    let partition = Partition::specialized();
    let mut atlas = GlyphAtlas::new(&TestAtlasHost);
    let mut space = InstanceSpace::new(());
    let mut path_tiles = PathTileCache::default();
    let mut frame = FrameData::<StandInSampling>::new(mask_staging()?);
    frame
        .pack_in_space(
            &plan,
            FrameShading {
                dual_source: DualSource::Supported,
                programs: &NoPrograms,
                routing: PieceRouting {
                    partition: &partition,
                    workload: None,
                },
            },
            RootInputs {
                external: &NoExternals,
                start: RootStart::Planned,
                output_headroom: PARITY_SPACE.headroom(),
            },
            SurfacePacking {
                atlas: &mut atlas,
                space: &mut space,
                path_tiles: &mut path_tiles,
            },
            FramesInFlight::default(),
            WorkingSpace::LinearRec2020,
        )
        .map_err(VulkanDrawError::from)?;

    let blurs: Vec<_> = frame.steps.iter().flat_map(Step::blurs).collect();
    let blur_steps: Vec<Vec<BlurStep>> = blurs
        .iter()
        .map(|job| {
            job.pass_sequence()
                .into_iter()
                .map(|pass| pass.step)
                .collect()
        })
        .collect();
    let two_level_2d = vec![
        BlurStep::Downsample,
        BlurStep::Downsample,
        BlurStep::Convolve2d,
        BlurStep::Upsample,
    ];
    let one_level_separable = vec![
        BlurStep::Downsample,
        BlurStep::ConvolveRows,
        BlurStep::ConvolveColumns,
    ];
    assert_eq!(
        blur_steps,
        [two_level_2d.clone(), two_level_2d, one_level_separable]
    );

    parity_with_reference(scene)?.assert_within_bounds("folded half-scale backdrop and group blur");
    Ok(())
}

#[test]
fn scrolling_and_clipped_non_rotated_paths_reuse_atlas_masks_and_match_reference()
-> Result<(), VulkanTestFailure> {
    let icon = icon_path()?;
    let paint = Paint::solid(WorkingColor::from_srgb_u8(230, 170, 80, 255));
    let scale = 2.0 * (16.0 / 24.0);
    let card_clip = rounded([0.0, 28.0, 156.0, 92.0], 12.0)?;
    let extent = PixelExtent::new(160, 96)?;
    let partition = Partition::specialized();
    let mut atlas = GlyphAtlas::new(&TestAtlasHost);
    let mut space = InstanceSpace::new(());
    let mut path_tiles = PathTileCache::default();
    let mut frame = FrameData::<StandInSampling>::new(mask_staging()?);
    let mut planner = FramePlanner::default();
    let mut session = FrameSession::default();

    let first_integer =
        AffineTransform::translation(12.0, 2.0)?.concat(AffineTransform::scale(scale, scale)?)?;
    let second_integer =
        AffineTransform::translation(64.0, 2.0)?.concat(AffineTransform::scale(scale, scale)?)?;
    let reflected_first =
        AffineTransform::translation(128.0, 2.0)?.concat(AffineTransform::scale(-1.0, 1.0)?)?;
    let reflected_second =
        AffineTransform::translation(148.0, 32.0)?.concat(AffineTransform::scale(-1.0, 1.0)?)?;
    let integer_scene = record(&mut session, extent, |draft| {
        draft.draw(|leaf| {
            leaf.transformed(first_integer, |inside| {
                inside.fill_path(Arc::clone(&icon), FillRule::NonZero, paint.clone());
            });
            leaf.transformed(second_integer, |inside| {
                inside.fill_path(Arc::clone(&icon), FillRule::NonZero, paint.clone());
            });
            leaf.transformed(reflected_first, |inside| {
                inside.fill_path(Arc::clone(&icon), FillRule::NonZero, paint.clone());
            });
            leaf.transformed(reflected_second, |inside| {
                inside.fill_path(Arc::clone(&icon), FillRule::NonZero, paint.clone());
            });
        });
    });
    parity_with_reference(integer_scene)?.assert_within_bounds("scaled integer shared path mask");

    let scroll_offsets = [[16.13, 40.27], [16.47, 41.81], [16.89, 43.39]];
    for (index, [scroll_x, scroll_y]) in scroll_offsets.into_iter().enumerate() {
        let scrolled = AffineTransform::translation(scroll_x, scroll_y)?
            .concat(AffineTransform::scale(scale, scale)?)?;

        let scene = record(&mut session, extent, |draft| {
            draft.draw(|leaf| {
                leaf.transformed(first_integer, |inside| {
                    inside.fill_path(Arc::clone(&icon), FillRule::NonZero, paint.clone());
                });
                leaf.transformed(second_integer, |inside| {
                    inside.fill_path(Arc::clone(&icon), FillRule::NonZero, paint.clone());
                });
                leaf.clipped(card_clip, |clipped| {
                    clipped.transformed(scrolled, |inside| {
                        inside.fill_path(Arc::clone(&icon), FillRule::NonZero, paint.clone());
                    });
                });
            });
        });
        let plan = planner.plan(scene)?;
        frame
            .pack_in_space(
                &plan,
                FrameShading {
                    dual_source: DualSource::Supported,
                    programs: &NoPrograms,
                    routing: PieceRouting {
                        partition: &partition,
                        workload: None,
                    },
                },
                RootInputs {
                    external: &NoExternals,
                    start: RootStart::Planned,
                    output_headroom: PARITY_SPACE.headroom(),
                },
                SurfacePacking {
                    atlas: &mut atlas,
                    space: &mut space,
                    path_tiles: &mut path_tiles,
                },
                FramesInFlight::default(),
                WorkingSpace::LinearRec2020,
            )
            .map_err(VulkanDrawError::from)?;
        let expected_uploads = if index == 0 { 2 } else { 0 };
        assert_eq!(frame.mask_uploads.len(), expected_uploads);

        let (executed, drawn) =
            with_test_device(|device| draw_planned(device, scene, PARITY_SPACE))?;
        assert_eq!(executed.metrics().primitive_count, 3);
        let reference = reference_frame(ReferencePrecision::ExactF64, scene, PARITY_SPACE)?;
        assert_rotated_working_parity(
            &format!("scroll frame {index}"),
            extent,
            &drawn.working,
            &reference.working,
        );
    }
    Ok(())
}

#[test]
fn non_power_of_two_blur_preserves_cross_axis_border_and_interior_parity()
-> Result<(), VulkanTestFailure> {
    let extent = PixelExtent::new(137, 113)?;
    let bg = RoundedRect::sharp(rect(0.0, 0.0, 137.0, 113.0)?);
    let top_band = RoundedRect::sharp(rect(0.0, 0.0, 137.0, 29.0)?);
    let left_band = RoundedRect::sharp(rect(0.0, 29.0, 41.0, 113.0)?);
    let accent = rounded([35.0, 23.0, 119.0, 97.0], 11.0)?;
    let small_blur_region = rounded([7.0, 11.0, 129.0, 53.0], 9.0)?;
    let wide_blur_region = rounded([11.0, 61.0, 127.0, 107.0], 12.0)?;
    let decal_card = rounded([19.0, 17.0, 117.0, 95.0], 10.0)?;
    let small_sigma = PositiveScalar::new(3.0)?;
    let wide_sigma = PositiveScalar::new(11.0)?;
    let decal_sigma = PositiveScalar::new(4.5)?;
    let mut session = FrameSession::default();
    let scene = record(&mut session, extent, |draft| {
        draft.draw(|leaf| {
            leaf.fill_rounded_rect(
                bg,
                Paint::solid(WorkingColor::from_srgb_u8(20, 32, 54, 255)),
            );
            leaf.fill_rounded_rect(
                top_band,
                Paint::solid(WorkingColor::from_srgb_u8(245, 75, 45, 255)),
            );
            leaf.fill_rounded_rect(
                left_band,
                Paint::solid(WorkingColor::from_srgb_u8(50, 220, 130, 255)),
            );
            leaf.fill_rounded_rect(
                accent,
                Paint::solid(WorkingColor::from_srgb_u8(70, 140, 250, 235)),
            );
            leaf.backdrop_blur(BackdropBlur {
                region: small_blur_region,
                sigma: small_sigma,
                edge_mode: BlurEdgeMode::Clamp,
                tint: None,
            });
            leaf.backdrop_blur(BackdropBlur {
                region: wide_blur_region,
                sigma: wide_sigma,
                edge_mode: BlurEdgeMode::Clamp,
                tint: Some(WorkingColor::from_srgb_u8(255, 255, 255, 36)),
            });
            leaf.grouped(
                Group {
                    opacity: UnitInterval::ONE,
                    blend: lavashell_draw::BlendMode::SrcOver,
                    blur: Some(decal_sigma),
                    program: None,
                },
                |inside| {
                    inside.fill_rounded_rect(
                        decal_card,
                        Paint::solid(WorkingColor::from_srgb_u8(240, 195, 65, 210)),
                    );
                },
            );
        });
    });
    parity_with_reference(scene)?.assert_within_bounds("npot blur cross-axis border parity");
    Ok(())
}
