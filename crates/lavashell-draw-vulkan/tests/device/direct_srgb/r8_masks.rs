// SPDX-License-Identifier: GPL-3.0-only
use super::super::pack_support::{NoExternals, NoPrograms, TestAtlasHost, mask_staging};
use super::super::{PARITY_SPACE, VulkanTestFailure, parity_with_reference, record, rect, rounded};
use super::{DIRECT_SRGB_OUTPUT, assert_parity, draw_on_sampled_target, point};
use lavashell_draw::{
    AffineTransform, AtlasFormat, DrawError, FillRule, FramePlanner, FrameSceneRef, FrameSession,
    FramesInFlight, GlyphAtlas, OutputColorSpace, Paint, PathCommand, PathContour, PathData,
    PixelExtent, PositiveScalar, RoundedRect, RoundedShadow, ShadowInterior, WorkingColor,
};
use lavashell_draw_gpu::{
    FrameData, FrameShading, InstanceSpace, PathTileCache, PieceRouting, RootInputs, RootStart,
    SurfacePacking, WorkingSpace,
};
use lavashell_draw_shaders::{DualSource, Partition};
use lavashell_draw_vulkan::VulkanDrawError;
use lavashell_test_draw_gpu::StandInSampling;
use std::sync::Arc;

fn icon_diamond() -> Result<Arc<PathData>, DrawError> {
    Ok(Arc::new(PathData::from_contours(vec![PathContour::new(
        vec![
            PathCommand::MoveTo(point(14.0, 2.0)?),
            PathCommand::LineTo(point(26.0, 14.0)?),
            PathCommand::LineTo(point(14.0, 26.0)?),
            PathCommand::LineTo(point(2.0, 14.0)?),
            PathCommand::Close,
        ],
    )])))
}

fn path_and_shadow_scene(session: &mut FrameSession) -> Result<FrameSceneRef<'_>, DrawError> {
    let icon = icon_diamond()?;
    let fill_a = Paint::solid(WorkingColor::from_srgb_u8(230, 130, 60, 255));
    let fill_b = Paint::solid(WorkingColor::from_srgb_u8(70, 190, 235, 255));
    let background = RoundedRect::sharp(rect(0.0, 0.0, 192.0, 160.0)?);
    let card = rounded([24.0, 48.0, 168.0, 132.0], 14.0)?;
    let shadow = RoundedShadow {
        caster: card,
        sigma: PositiveScalar::new(16.0)?,
        color: WorkingColor::from_srgb_u8(0, 0, 0, 160),
        interior: ShadowInterior::Cut,
    };
    let icon_a = AffineTransform::translation(28.0, 10.0)?;
    let icon_b = AffineTransform::translation(118.0, 10.0)?;
    Ok(record(session, PixelExtent::new(192, 160)?, |draft| {
        draft.clear(WorkingColor::TRANSPARENT);
        draft.draw(|leaf| {
            leaf.fill_rounded_rect(
                background,
                Paint::solid(WorkingColor::from_srgb_u8(24, 30, 44, 255)),
            );
            leaf.rounded_shadow(shadow);
            leaf.fill_rounded_rect(
                card,
                Paint::solid(WorkingColor::from_srgb_u8(240, 244, 250, 255)),
            );
            leaf.transformed(icon_a, |at| {
                at.fill_path(Arc::clone(&icon), FillRule::NonZero, fill_a);
            });
            leaf.transformed(icon_b, |at| {
                at.fill_path(icon, FillRule::NonZero, fill_b);
            });
        });
    }))
}

fn uploaded_mask_formats(
    plan: &lavashell_draw::ExecutionPlan,
    working_space: WorkingSpace,
) -> Result<Vec<AtlasFormat>, VulkanTestFailure> {
    let partition = Partition::specialized();
    let mut atlas = GlyphAtlas::new(&TestAtlasHost);
    let mut space = InstanceSpace::new(());
    let mut path_tiles = PathTileCache::default();
    let mut frame = FrameData::<StandInSampling>::new(mask_staging()?);
    frame
        .pack_in_space(
            plan,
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
                output_headroom: OutputColorSpace::SrgbRgba8EncodedOnWrite.headroom(),
            },
            SurfacePacking {
                atlas: &mut atlas,
                space: &mut space,
                path_tiles: &mut path_tiles,
            },
            FramesInFlight::default(),
            working_space,
        )
        .map_err(VulkanDrawError::from)?;
    Ok(frame
        .mask_uploads
        .iter()
        .map(|upload| upload.slot.format)
        .collect())
}

fn glow_over_black_scene(session: &mut FrameSession) -> Result<FrameSceneRef<'_>, DrawError> {
    let background = RoundedRect::sharp(rect(0.0, 0.0, 192.0, 160.0)?);
    let card = rounded([40.0, 40.0, 152.0, 120.0], 14.0)?;
    let glow = RoundedShadow {
        caster: card,
        sigma: PositiveScalar::new(16.0)?,
        color: WorkingColor::from_srgb_u8(255, 255, 255, 200),
        interior: ShadowInterior::Cut,
    };
    Ok(record(session, PixelExtent::new(192, 160)?, |draft| {
        draft.clear(WorkingColor::TRANSPARENT);
        draft.draw(|leaf| {
            leaf.fill_rounded_rect(
                background,
                Paint::solid(WorkingColor::from_srgb_u8(0, 0, 0, 255)),
            );
            leaf.rounded_shadow(glow);
            leaf.fill_rounded_rect(
                card,
                Paint::solid(WorkingColor::from_srgb_u8(24, 30, 44, 255)),
            );
        });
    }))
}

#[test]
fn cached_path_and_shadow_masks_use_r8_on_srgb_and_r16f_on_f16_with_gpu_parity()
-> Result<(), VulkanTestFailure> {
    let mut session = FrameSession::default();
    let scene = path_and_shadow_scene(&mut session)?;
    let plan = FramePlanner::default().plan(scene)?;

    assert_eq!(
        uploaded_mask_formats(&plan, WorkingSpace::LinearSrgb)?,
        [AtlasFormat::R8, AtlasFormat::R8]
    );
    assert_eq!(
        uploaded_mask_formats(&plan, WorkingSpace::LinearRec2020)?,
        [AtlasFormat::R16F, AtlasFormat::R16F]
    );

    let (srgb_completed, srgb_pixels) = draw_on_sampled_target(DIRECT_SRGB_OUTPUT, &plan)?;
    assert_eq!(srgb_completed.metrics.pass_count, 1);
    assert_parity(
        &srgb_pixels,
        scene,
        OutputColorSpace::SrgbRgba8EncodedOnWrite,
        1,
        "direct srgb R8 path and shadow masks",
    )?;

    parity_with_reference(scene)?.assert_within_bounds(&format!(
        "f16 R16F path and shadow masks ({PARITY_SPACE:?})"
    ));

    let glow_scene = glow_over_black_scene(&mut session)?;
    let glow_plan = FramePlanner::default().plan(glow_scene)?;
    assert_eq!(
        uploaded_mask_formats(&glow_plan, WorkingSpace::LinearSrgb)?,
        [AtlasFormat::R16F]
    );
    let (glow_completed, glow_pixels) = draw_on_sampled_target(DIRECT_SRGB_OUTPUT, &glow_plan)?;
    assert_eq!(glow_completed.metrics.pass_count, 1);
    assert_parity(
        &glow_pixels,
        glow_scene,
        OutputColorSpace::SrgbRgba8EncodedOnWrite,
        1,
        "direct srgb R16F bright white glow over black",
    )?;
    Ok(())
}
