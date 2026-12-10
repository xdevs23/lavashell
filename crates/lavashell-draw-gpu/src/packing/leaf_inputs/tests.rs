// SPDX-License-Identifier: GPL-3.0-only
use crate::error::GpuDrawError;
use crate::frame_inputs::{
    BoundExternalImages, ProgramSupport, RootInputs, SampledExternal, TexelExtent,
};
use crate::instance_space::InstanceSpace;
use crate::packing::{FrameData, FrameShading, PathTileCache, PieceRouting, SurfacePacking};
use crate::staged_bytes::{MaskStaging, TexelStaging};
use crate::steps::RootStart;
use lavashell_draw::{
    AtlasFormat, ColorPrimaries, DrawError, ExternalAlpha, ExternalColor, ExternalImageId,
    FramePlanner, FrameSession, FramesInFlight, GlyphAtlas, GlyphAtlasHost, ImageBrush,
    ImageFilter, ImageSource, OutputColorSpace, OutputHeadroom, PixelExtent, PixelRect, ProgramId,
    RetainedLeaf, SampledTransfer,
};
use lavashell_draw_shaders::shader_codes::ExternalFiltering;
use lavashell_draw_shaders::{DualSource, Partition};
use lavashell_test_draw_gpu::StandInSampling;
use std::num::NonZeroUsize;

const SIDE: u32 = 32;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum PackOutcome {
    Repacked,
    Reused,
}

#[derive(Debug, thiserror::Error)]
enum LeafInputTestFailure {
    #[error(transparent)]
    Draw(#[from] DrawError),
    #[error(transparent)]
    Gpu(#[from] GpuDrawError),
}

struct UnlimitedAtlasHost;

impl GlyphAtlasHost for UnlimitedAtlasHost {
    fn largest_image_side(&self) -> u32 {
        SIDE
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
    fn draws_program(&self, _: ProgramId) -> bool {
        false
    }
}

struct SingleExternal {
    image: ExternalImageId,
    sampled: SampledExternal<StandInSampling>,
}

impl BoundExternalImages for SingleExternal {
    type Sampling = StandInSampling;

    fn sampled(&self, image: &ExternalImageId) -> Option<SampledExternal<StandInSampling>> {
        (*image == self.image).then_some(self.sampled)
    }
}

fn mask_staging() -> Result<MaskStaging, GpuDrawError> {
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

struct LeafPacker {
    frame: FrameData<StandInSampling>,
    partition: Partition,
    atlas: GlyphAtlas,
    space: InstanceSpace<StandInSampling, ()>,
    path_tiles: PathTileCache,
    packed_frames: u64,
}

impl LeafPacker {
    fn new() -> Result<Self, GpuDrawError> {
        Ok(Self {
            frame: FrameData::new(mask_staging()?),
            partition: Partition::full(),
            atlas: GlyphAtlas::new(&UnlimitedAtlasHost),
            space: InstanceSpace::new(()),
            path_tiles: PathTileCache::default(),
            packed_frames: 0,
        })
    }

    fn pack_retained(
        &mut self,
        leaf: &RetainedLeaf,
        external: &SingleExternal,
        output_headroom: OutputHeadroom,
    ) -> Result<PackOutcome, LeafInputTestFailure> {
        let mut session = FrameSession::default();
        let mut draft = session.begin(PixelExtent::new(SIDE, SIDE)?);
        draft.draw(|frame| frame.place_retained(leaf));
        let plan = FramePlanner::default().plan(draft.finish_borrowed())?;
        let progress = FramesInFlight::new(self.packed_frames, self.packed_frames)?;
        self.atlas.start_frame(&UnlimitedAtlasHost);
        self.space.start_frame();
        self.frame.pack(
            &plan,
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
        self.atlas.commit_frame();
        self.space.commit_frame();
        self.packed_frames += 1;
        Ok(if self.frame.space_writes.is_empty() {
            PackOutcome::Reused
        } else {
            PackOutcome::Repacked
        })
    }
}

fn external_leaf(
    image: &ExternalImageId,
    transfer: SampledTransfer,
) -> Result<RetainedLeaf, LeafInputTestFailure> {
    let extent = PixelExtent::new(SIDE, SIDE)?;
    let brush = ImageBrush {
        image: ImageSource::External {
            image: image.clone(),
            crop: extent.pixel_range(),
            color: ExternalColor {
                primaries: ColorPrimaries::Rec2020,
                transfer,
                alpha: ExternalAlpha::Undefined,
            },
            filter: ImageFilter::Nearest,
        },
        source: PixelRect::from_extent(extent),
        destination: PixelRect::from_extent(extent),
    };
    Ok(RetainedLeaf::record(|leaf| leaf.draw_image(brush))?)
}

#[test]
fn headroom_changes_repack_hdr_retained_leaves_without_invalidating_srgb_leaves()
-> Result<(), LeafInputTestFailure> {
    let image = ExternalImageId::unique();
    let external = SingleExternal {
        image: image.clone(),
        sampled: SampledExternal {
            extent: TexelExtent {
                width: SIDE,
                height: SIDE,
            },
            sampling: StandInSampling::Decoded,
            filtering: ExternalFiltering::BetweenDecodedTexels,
            crop_inset: 0.0,
        },
    };
    let sdr_headroom = OutputColorSpace::SrgbRgba8.headroom();
    let hdr_headroom = OutputColorSpace::WorkingRgba16F.headroom();

    for (transfer, expected_on_headroom_change) in [
        (SampledTransfer::Srgb, PackOutcome::Reused),
        (SampledTransfer::Pq, PackOutcome::Repacked),
        (SampledTransfer::Hlg, PackOutcome::Repacked),
        (SampledTransfer::Linear, PackOutcome::Repacked),
    ] {
        let leaf = external_leaf(&image, transfer)?;
        let mut packer = LeafPacker::new()?;
        assert_eq!(
            packer.pack_retained(&leaf, &external, hdr_headroom)?,
            PackOutcome::Repacked,
            "{transfer:?}: initial pack must write the leaf"
        );
        assert_eq!(
            packer.pack_retained(&leaf, &external, hdr_headroom)?,
            PackOutcome::Reused,
            "{transfer:?}: repeated headroom must reuse the retained leaf"
        );
        assert_eq!(
            packer.pack_retained(&leaf, &external, sdr_headroom)?,
            expected_on_headroom_change,
            "{transfer:?}: unexpected cache decision on headroom change"
        );
        assert_eq!(
            packer.pack_retained(&leaf, &external, sdr_headroom)?,
            PackOutcome::Reused,
            "{transfer:?}: repeated SDR headroom must reuse the retained leaf"
        );
    }
    Ok(())
}
