// SPDX-License-Identifier: GPL-3.0-only
use crate::error::GpuDrawError;
use crate::frame_inputs::{BoundExternalImages, SampledExternal, TexelExtent};
use crate::packing::test_support::SurfacePacker;
use lavashell_draw::{
    ColorPrimaries, DrawError, ExternalAlpha, ExternalColor, ExternalImageId, FramePlanner,
    FrameSession, ImageBrush, ImageFilter, ImageSource, OutputColorSpace, OutputHeadroom,
    PixelExtent, PixelRect, RetainedLeaf, SampledTransfer,
};
use lavashell_draw_shaders::shader_codes::ExternalFiltering;
use lavashell_test_draw_gpu::StandInSampling;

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

fn pack_retained(
    packer: &mut SurfacePacker,
    leaf: &RetainedLeaf,
    external: &SingleExternal,
    output_headroom: OutputHeadroom,
) -> Result<PackOutcome, LeafInputTestFailure> {
    let mut session = FrameSession::default();
    let mut draft = session.begin(PixelExtent::new(SIDE, SIDE)?);
    draft.draw(|frame| frame.place_retained(leaf));
    let plan = FramePlanner::default().plan(draft.finish_borrowed())?;
    packer.pack_plan(&plan, external, output_headroom, true)?;
    Ok(if packer.frame.space_writes.is_empty() {
        PackOutcome::Reused
    } else {
        PackOutcome::Repacked
    })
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
        let mut packer = SurfacePacker::new(SIDE)?;
        assert_eq!(
            pack_retained(&mut packer, &leaf, &external, hdr_headroom)?,
            PackOutcome::Repacked,
            "{transfer:?}: initial pack must write the leaf"
        );
        assert_eq!(
            pack_retained(&mut packer, &leaf, &external, hdr_headroom)?,
            PackOutcome::Reused,
            "{transfer:?}: repeated headroom must reuse the retained leaf"
        );
        assert_eq!(
            pack_retained(&mut packer, &leaf, &external, sdr_headroom)?,
            expected_on_headroom_change,
            "{transfer:?}: unexpected cache decision on headroom change"
        );
        assert_eq!(
            pack_retained(&mut packer, &leaf, &external, sdr_headroom)?,
            PackOutcome::Reused,
            "{transfer:?}: repeated SDR headroom must reuse the retained leaf"
        );
    }
    Ok(())
}
