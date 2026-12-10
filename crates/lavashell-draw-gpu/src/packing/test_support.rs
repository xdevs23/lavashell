// SPDX-License-Identifier: GPL-3.0-only
use crate::error::GpuDrawError;
use crate::frame_inputs::{BoundExternalImages, ProgramSupport, RootInputs, SampledExternal};
use crate::instance_space::InstanceSpace;
use crate::packing::{FrameData, FrameShading, PathTileCache, PieceRouting, SurfacePacking};
use crate::staged_bytes::{MaskStaging, TexelStaging};
use crate::steps::RootStart;
use lavashell_draw::{
    AtlasFormat, ExecutionPlan, ExternalImageId, FramesInFlight, GlyphAtlas, GlyphAtlasHost,
    OutputHeadroom, ProgramId,
};
use lavashell_draw_shaders::{DualSource, Partition};
use lavashell_test_draw_gpu::StandInSampling;
use std::num::NonZeroUsize;

pub(super) struct UnlimitedAtlasHost {
    pub(super) side: u32,
}

impl GlyphAtlasHost for UnlimitedAtlasHost {
    fn largest_image_side(&self) -> u32 {
        self.side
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
    fn draws_program(&self, _: ProgramId) -> bool {
        false
    }
}

pub(super) struct NoExternalImages;

impl BoundExternalImages for NoExternalImages {
    type Sampling = StandInSampling;

    fn sampled(&self, _: &ExternalImageId) -> Option<SampledExternal<StandInSampling>> {
        None
    }
}

pub(super) fn mask_staging() -> Result<MaskStaging, GpuDrawError> {
    MaskStaging::new(|format| {
        let texel_bytes = match format {
            AtlasFormat::R8 => NonZeroUsize::MIN,
            AtlasFormat::Rgba8 => NonZeroUsize::MIN.saturating_add(3),
        };
        Ok(TexelStaging {
            texel_bytes: texel_bytes.get(),
            offset_alignment: texel_bytes,
        })
    })
}

pub(super) struct SurfacePacker {
    pub(super) frame: FrameData<StandInSampling>,
    partition: Partition,
    atlas_host: UnlimitedAtlasHost,
    pub(super) atlas: GlyphAtlas,
    pub(super) space: InstanceSpace<StandInSampling, ()>,
    pub(super) path_tiles: PathTileCache,
    packed_frames: u64,
}

impl SurfacePacker {
    pub(super) fn new(side: u32) -> Result<Self, GpuDrawError> {
        Self::with_partition(side, Partition::full())
    }

    pub(super) fn with_partition(side: u32, partition: Partition) -> Result<Self, GpuDrawError> {
        let atlas_host = UnlimitedAtlasHost { side };
        let atlas = GlyphAtlas::new(&atlas_host);
        Ok(Self {
            frame: FrameData::new(mask_staging()?),
            partition,
            atlas_host,
            atlas,
            space: InstanceSpace::new(()),
            path_tiles: PathTileCache::default(),
            packed_frames: 0,
        })
    }

    pub(super) fn pack_plan(
        &mut self,
        plan: &ExecutionPlan,
        external: &dyn BoundExternalImages<Sampling = StandInSampling>,
        output_headroom: OutputHeadroom,
        commit: bool,
    ) -> Result<(), GpuDrawError> {
        let progress = FramesInFlight::new(self.packed_frames, self.packed_frames)?;
        self.atlas.start_frame(&self.atlas_host);
        self.space.start_frame();
        self.frame.pack(
            plan,
            FrameShading {
                dual_source: DualSource::Supported,
                programs: &NoPrograms,
                routing: PieceRouting {
                    partition: &self.partition,
                    workload: None,
                },
            },
            RootInputs {
                external,
                start: RootStart::Planned,
                output_headroom,
            },
            SurfacePacking {
                atlas: &mut self.atlas,
                space: &mut self.space,
                path_tiles: &mut self.path_tiles,
            },
            progress,
        )?;
        if commit {
            self.atlas.commit_frame();
            self.space.commit_frame();
            self.packed_frames += 1;
        }
        Ok(())
    }
}
