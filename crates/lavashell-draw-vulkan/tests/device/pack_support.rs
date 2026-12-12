// SPDX-License-Identifier: GPL-3.0-only
use super::VulkanTestFailure;
use lavashell_draw::{
    AtlasFormat, ExecutionPlan, ExternalImageId, FramesInFlight, GlyphAtlas, GlyphAtlasHost,
    OutputColorSpace, OutputHeadroom, ProgramId,
};
use lavashell_draw_gpu::{
    BoundExternalImages, FrameData, FrameShading, InstanceSpace, MaskStaging, PathTileCache,
    PieceRouting, ProgramSupport, RootInputs, RootStart, SampledExternal, SurfacePacking,
    TexelStaging, WorkingSpace,
};
use lavashell_draw_shaders::{DualSource, Partition};
use lavashell_draw_vulkan::VulkanDrawError;
use lavashell_test_draw_gpu::StandInSampling;
use std::num::NonZeroUsize;

pub(super) struct TestAtlasHost;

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

pub(super) struct NoPrograms;

impl ProgramSupport for NoPrograms {
    fn draws_program(&self, _program: ProgramId) -> bool {
        false
    }
}

pub(super) struct NoExternals;

impl BoundExternalImages for NoExternals {
    type Sampling = StandInSampling;

    fn sampled(&self, _image: &ExternalImageId) -> Option<SampledExternal<StandInSampling>> {
        None
    }
}

pub(super) fn mask_staging() -> Result<MaskStaging, VulkanTestFailure> {
    MaskStaging::new(|format| {
        let texel_bytes = match format {
            AtlasFormat::R8 => NonZeroUsize::MIN,
            AtlasFormat::R16F => NonZeroUsize::MIN.saturating_add(1),
            AtlasFormat::Rgba8 | AtlasFormat::Rgba8Srgb => NonZeroUsize::MIN.saturating_add(3),
            AtlasFormat::Rgba16F => NonZeroUsize::MIN.saturating_add(7),
        };
        Ok(TexelStaging {
            texel_bytes: texel_bytes.get(),
            offset_alignment: texel_bytes,
        })
    })
}

pub(super) fn pack_specialized(
    plan: &ExecutionPlan,
) -> Result<FrameData<StandInSampling>, VulkanTestFailure> {
    pack_specialized_in_space(plan, WorkingSpace::LinearRec2020)
}

pub(super) fn pack_specialized_in_space(
    plan: &ExecutionPlan,
    working_space: WorkingSpace,
) -> Result<FrameData<StandInSampling>, VulkanTestFailure> {
    let host = TestAtlasHost;
    let mut atlas = GlyphAtlas::new(&host);
    atlas.start_frame(&host);
    let mut space = InstanceSpace::new(());
    space.start_frame();
    let mut path_tiles = PathTileCache::default();
    let mut frame = FrameData::new(mask_staging()?);
    if working_space == WorkingSpace::LinearSrgb {
        let prepared = frame
            .prepare_working_space(
                plan,
                OutputColorSpace::SrgbRgba8EncodedOnWrite,
                RootStart::Planned,
                &atlas,
            )
            .map_err(VulkanDrawError::from)?;
        assert_eq!(prepared, WorkingSpace::LinearSrgb);
        assert!(frame.try_place_prepared_ramps(&mut atlas));
    }
    let partition = Partition::specialized();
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
                output_headroom: OutputHeadroom::Unbounded,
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
    Ok(frame)
}
