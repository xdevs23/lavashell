// SPDX-License-Identifier: GPL-3.0-only
use super::glyphs::Line;
use super::{VulkanTestFailure, parity_with_reference, record, rect, rounded};
use lavashell_draw::{
    AffineTransform, AtlasFormat, DrawError, ExternalImageId, FillRule, FramePlanner,
    FrameSceneRef, FrameSession, FramesInFlight, GlyphAtlas, GlyphAtlasHost, GlyphMaskKind,
    GradientExtend, GradientKind, GradientSpec, GradientStop, GradientStops, Group,
    InterpolationSpace, LeafDraft, OutputColorSpace, Paint, PathCommand, PathContour, PathData,
    PixelExtent, PositiveScalar, ProgramId, RoundedRect, RoundedShadow, ShadowInterior,
    UnitInterval, VectorPoint, WorkingColor,
};
use lavashell_draw_gpu::{
    BoundExternalImages, FrameData, FrameShading, ImageTexture, InstanceSpace, MaskStaging,
    PathTileCache, PieceRouting, ProgramSupport, RootInputs, RootStart, SampledExternal, Shading,
    Step, SurfacePacking, TexelStaging,
};
use lavashell_draw_shaders::{DualSource, Partition, ShaderFeature};
use lavashell_draw_vulkan::VulkanDrawError;
use lavashell_enum_values::FlagSet;
use lavashell_test_draw_gpu::StandInSampling;
use std::num::NonZeroUsize;
use std::sync::Arc;

#[derive(Clone, Copy)]
enum ExpectedRoute {
    Ramp,
    AnalyticalFallback,
}

struct TestAtlasHost;

impl GlyphAtlasHost for TestAtlasHost {
    fn largest_image_side(&self) -> u32 {
        1024
    }

    fn frames_in_flight(&self) -> FramesInFlight {
        FramesInFlight::default()
    }

    fn spare_memory_bytes(&self) -> Option<u64> {
        None
    }
}

struct NoPrograms;

impl ProgramSupport for NoPrograms {
    fn draws_program(&self, _program: ProgramId) -> bool {
        false
    }
}

struct NoExternals;

impl BoundExternalImages for NoExternals {
    type Sampling = StandInSampling;

    fn sampled(&self, _image: &ExternalImageId) -> Option<SampledExternal<StandInSampling>> {
        None
    }
}

fn test_mask_staging() -> Result<MaskStaging, VulkanTestFailure> {
    MaskStaging::new(|format| {
        let texel_bytes = match format {
            AtlasFormat::R8 => NonZeroUsize::MIN,
            AtlasFormat::R16F => NonZeroUsize::MIN.saturating_add(1),
            AtlasFormat::Rgba8 => NonZeroUsize::MIN.saturating_add(3),
            AtlasFormat::Rgba16F => NonZeroUsize::MIN.saturating_add(7),
        };
        Ok(TexelStaging {
            texel_bytes: texel_bytes.get(),
            offset_alignment: texel_bytes,
        })
    })
}

fn assert_scene_route(
    scene: FrameSceneRef<'_>,
    expected: ExpectedRoute,
    label: &str,
) -> Result<(), VulkanTestFailure> {
    let plan = FramePlanner::default().plan(scene)?;
    let partition = Partition::specialized();
    let mut atlas = GlyphAtlas::new(&TestAtlasHost);
    let mut space = InstanceSpace::new(());
    let mut path_tiles = PathTileCache::default();
    let mut frame = FrameData::<StandInSampling>::new(test_mask_staging()?);
    frame
        .pack(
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
                output_headroom: OutputColorSpace::SrgbRgba8.headroom(),
            },
            SurfacePacking {
                atlas: &mut atlas,
                space: &mut space,
                path_tiles: &mut path_tiles,
            },
            FramesInFlight::default(),
        )
        .map_err(VulkanDrawError::from)?;
    let runs: Vec<_> = frame.steps.iter().flat_map(Step::runs).collect();
    assert!(!runs.is_empty(), "{label}: expected at least one draw run");
    let has_gradient_feature = runs.iter().any(|run| match run.shading {
        Shading::Built(_brushing, group) => group.features().contains(ShaderFeature::Gradient),
        Shading::Program(..) | Shading::External(..) => false,
    });
    let all_use_ramp_atlas = runs
        .iter()
        .all(|run| matches!(run.image, Some(ImageTexture::Atlas(_))));
    let any_uses_ramp_atlas = runs
        .iter()
        .any(|run| matches!(run.image, Some(ImageTexture::Atlas(_))));
    match expected {
        ExpectedRoute::Ramp => {
            assert!(
                !has_gradient_feature,
                "{label}: smooth ramp unexpectedly enabled ShaderFeature::Gradient"
            );
            assert!(
                all_use_ramp_atlas,
                "{label}: expected every run to sample ImageTexture::Atlas"
            );
        }
        ExpectedRoute::AnalyticalFallback => {
            assert!(
                has_gradient_feature,
                "{label}: fallback gradient did not enable ShaderFeature::Gradient"
            );
            assert!(
                !any_uses_ramp_atlas,
                "{label}: fallback gradient unexpectedly sampled ImageTexture::Atlas"
            );
        }
    }
    Ok(())
}

fn point(x: f64, y: f64) -> Result<VectorPoint, DrawError> {
    Ok(VectorPoint::new(x, y)?)
}

fn smooth_stops() -> Result<GradientStops, DrawError> {
    GradientStops::new(
        GradientStop::new(
            UnitInterval::ZERO,
            WorkingColor::from_srgb_u8(235, 70, 45, 255),
        ),
        vec![GradientStop::new(
            UnitInterval::ONE,
            WorkingColor::from_srgb_u8(40, 125, 240, 255),
        )],
    )
}

fn kinked_three_stops() -> Result<GradientStops, DrawError> {
    GradientStops::new(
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
    )
}

fn filled_square_path(side: f64) -> Result<Arc<PathData>, DrawError> {
    Ok(Arc::new(PathData::from_contours(vec![PathContour::new(
        vec![
            PathCommand::MoveTo(point(0.0, 0.0)?),
            PathCommand::LineTo(point(side, 0.0)?),
            PathCommand::LineTo(point(side, side)?),
            PathCommand::LineTo(point(0.0, side)?),
            PathCommand::Close,
        ],
    )])))
}

#[test]
fn ramp_linear_and_radial_match_reference_across_spaces_and_extend_modes()
-> Result<(), VulkanTestFailure> {
    let stops = smooth_stops()?;
    let linear_box = rounded([8.0, 8.0, 120.0, 60.0], 10.0)?;
    let radial_box = rounded([8.0, 68.0, 120.0, 120.0], 12.0)?;
    for space in InterpolationSpace::ALL {
        for extend in GradientExtend::ALL {
            let linear = Paint::gradient(Arc::new(GradientSpec::new(
                GradientKind::Linear {
                    start: point(32.3, 18.1)?,
                    end: point(76.7, 46.4)?,
                },
                stops.clone(),
                extend,
                space,
            )?));
            let radial = Paint::gradient(Arc::new(GradientSpec::new(
                GradientKind::Radial {
                    center: point(64.2, 94.3)?,
                    radius: PositiveScalar::new(22.7)?,
                },
                stops.clone(),
                extend,
                space,
            )?));
            let label = format!("ramp {space:?} {extend:?}");
            let mut session = FrameSession::default();
            let scene = record(&mut session, PixelExtent::new(128, 128)?, |draft| {
                draft.clear(WorkingColor::from_srgb_u8(18, 22, 28, 255));
                draft.draw(|leaf| {
                    leaf.fill_rounded_rect(linear_box, linear);
                    leaf.fill_rounded_rect(radial_box, radial);
                });
            });
            assert_scene_route(scene, ExpectedRoute::Ramp, &label)?;
            parity_with_reference(scene)?.assert_within_bounds(&label);
        }
    }
    Ok(())
}

fn assert_case(
    label: &str,
    expected: ExpectedRoute,
    draw_case: impl FnOnce(&mut LeafDraft),
) -> Result<(), VulkanTestFailure> {
    let mut session = FrameSession::default();
    let scene = record(&mut session, PixelExtent::new(160, 160)?, |draft| {
        draft.clear(WorkingColor::from_srgb_u8(24, 28, 36, 255));
        draft.draw(draw_case);
    });
    assert_scene_route(scene, expected, label)?;
    parity_with_reference(scene)?.assert_within_bounds(label);
    Ok(())
}

#[test]
fn ramp_matches_reference_under_transforms_opacity_and_glyphs() -> Result<(), VulkanTestFailure> {
    let stops = smooth_stops()?;
    let linear = Paint::gradient(Arc::new(GradientSpec::new(
        GradientKind::Linear {
            start: point(0.0, 0.0)?,
            end: point(64.0, 24.0)?,
        },
        stops.clone(),
        GradientExtend::Mirror,
        InterpolationSpace::Oklab,
    )?));
    let radial = Paint::gradient(Arc::new(GradientSpec::new(
        GradientKind::Radial {
            center: point(40.2, 40.3)?,
            radius: PositiveScalar::new(28.7)?,
        },
        stops,
        GradientExtend::Repeat,
        InterpolationSpace::Srgb,
    )?));
    let gray_line = Line::quarter_pixel(GlyphMaskKind::Grayscale, 0..8, [14.0, 92.0]).run()?;
    let subpixel_line =
        Line::quarter_pixel(GlyphMaskKind::SubpixelRgb, 0..8, [14.0, 112.0]).run()?;
    let rotated = AffineTransform::translation(22.0, 14.0)?
        .concat(AffineTransform::rotation(0.35)?)?
        .concat(AffineTransform::scale(1.15, 0.85)?)?;
    let radial_shift =
        AffineTransform::translation(78.0, 6.0)?.concat(AffineTransform::rotation(-0.25)?)?;
    let card = RoundedRect::sharp(rect(0.0, 0.0, 56.0, 44.0)?);
    let orb = rounded([10.0, 10.0, 72.0, 72.0], 24.0)?;
    let translucent = Group::with_opacity(UnitInterval::new(0.45)?);

    assert_case("rotated linear ramp", ExpectedRoute::Ramp, |leaf| {
        leaf.transformed(rotated, |inside| {
            inside.fill_rounded_rect(card, linear.clone());
        });
    })?;
    assert_case(
        "translucent rotated radial ramp",
        ExpectedRoute::Ramp,
        |leaf| {
            leaf.grouped(translucent.clone(), |group| {
                group.transformed(radial_shift, |inside| {
                    inside.fill_rounded_rect(orb, radial.clone());
                });
            });
        },
    )?;
    assert_case(
        "translucent gray gradient glyphs",
        ExpectedRoute::Ramp,
        |leaf| {
            leaf.grouped(translucent, |group| {
                group.draw_glyphs(Arc::clone(&gray_line), linear);
            });
        },
    )?;
    assert_case("subpixel gradient glyphs", ExpectedRoute::Ramp, |leaf| {
        leaf.draw_glyphs(Arc::clone(&subpixel_line), radial);
    })?;
    Ok(())
}

#[test]
fn kinked_and_hard_stop_gradients_fall_back_and_match_reference() -> Result<(), VulkanTestFailure> {
    let mid = UnitInterval::new(0.5)?;
    let hard_red = WorkingColor::from_srgb_u8(255, 60, 60, 255);
    let hard_green = WorkingColor::from_srgb_u8(40, 200, 120, 255);
    let hard = Paint::gradient(Arc::new(GradientSpec::new(
        GradientKind::Linear {
            start: point(8.3, 108.1)?,
            end: point(152.7, 124.4)?,
        },
        GradientStops::new(
            GradientStop::new(UnitInterval::ZERO, hard_red),
            vec![
                GradientStop::new(mid, hard_red),
                GradientStop::new(mid, hard_green),
                GradientStop::new(UnitInterval::ONE, hard_green),
            ],
        )?,
        GradientExtend::Clamp,
        InterpolationSpace::LinearRec2020,
    )?));
    let kinked = Paint::gradient(Arc::new(GradientSpec::new(
        GradientKind::Linear {
            start: point(32.3, 18.1)?,
            end: point(76.7, 46.4)?,
        },
        kinked_three_stops()?,
        GradientExtend::Clamp,
        InterpolationSpace::Srgb,
    )?));
    let hard_bar = rounded([8.0, 122.0, 152.0, 150.0], 6.0)?;
    let kinked_box = rounded([8.0, 8.0, 140.0, 60.0], 8.0)?;

    assert_case(
        "kinked three-stop fallback",
        ExpectedRoute::AnalyticalFallback,
        |leaf| {
            leaf.fill_rounded_rect(kinked_box, kinked);
        },
    )?;
    assert_case(
        "hard-stop fallback",
        ExpectedRoute::AnalyticalFallback,
        |leaf| {
            leaf.fill_rounded_rect(hard_bar, hard);
        },
    )?;
    Ok(())
}

#[test]
fn hardware_bilinear_shadow_mask_does_not_bleed_from_adjacent_r16f_atlas_tiles()
-> Result<(), VulkanTestFailure> {
    let solid_tiles: Vec<_> = [28.0, 32.0, 36.0, 40.0, 44.0, 48.0, 52.0, 56.0]
        .into_iter()
        .map(filled_square_path)
        .collect::<Result<_, _>>()?;
    let shifts: Vec<_> = (0_u32..)
        .take(solid_tiles.len())
        .map(|index| {
            let column = f64::from(index % 4);
            let row = f64::from(index / 4);
            AffineTransform::translation(column * 44.0 + 2.0, row * 64.0 + 2.0)
        })
        .collect::<Result<_, _>>()?;
    let caster = rounded([52.0, 44.0, 124.0, 100.0], 14.0)?;
    let shadow = RoundedShadow {
        caster,
        sigma: PositiveScalar::new(16.0)?,
        color: WorkingColor::from_srgb_u8(255, 240, 220, 255),
        interior: ShadowInterior::Cut,
    };
    let mut session = FrameSession::default();
    let scene = record(&mut session, PixelExtent::new(184, 144)?, |draft| {
        draft.clear(WorkingColor::from_srgb_u8(10, 12, 16, 255));
        draft.draw(|leaf| {
            for (tile, &shift) in solid_tiles.iter().zip(&shifts) {
                leaf.transformed(shift, |placed| {
                    placed.fill_path(
                        Arc::clone(tile),
                        FillRule::NonZero,
                        Paint::solid(WorkingColor::from_srgb_u8(240, 60, 60, 255)),
                    );
                });
            }
            leaf.rounded_shadow(shadow);
        });
    });
    parity_with_reference(scene)?
        .assert_within_bounds("bilinear shadow mask beside adjacent solid r16f tiles");
    Ok(())
}
