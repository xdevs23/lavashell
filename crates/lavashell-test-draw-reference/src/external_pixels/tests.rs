// SPDX-License-Identifier: GPL-3.0-only
use super::*;
use lavashell_draw::{
    ColorPrimaries, ExternalAlpha, ExternalColor, ImageFilter, ImageSampling, OutputHeadroom,
    PixelExtent, PixelRange, SampledTransfer, WorkingImage,
};
use std::sync::Arc;

const LINEAR_WORKING: ExternalColor = ExternalColor {
    primaries: ColorPrimaries::Rec2020,
    transfer: SampledTransfer::Linear,
    alpha: ExternalAlpha::Premultiplied,
};

const SRGB: ExternalColor = ExternalColor {
    primaries: ColorPrimaries::Srgb,
    transfer: SampledTransfer::Srgb,
    alpha: ExternalAlpha::Premultiplied,
};

#[derive(Debug, thiserror::Error)]
enum BindingTestFailure {
    #[error(transparent)]
    Draw(#[from] DrawError),
    #[error("the process ran out of image ids")]
    NoImageId,
}

fn sampled() -> Result<Arc<SampledImage>, BindingTestFailure> {
    let extent = PixelExtent::new(2, 2)?;
    Ok(Arc::new(SampledImage::filled(extent, [0.2, 0.4, 0.6, 0.8])))
}

fn external_source(image: &ExternalImageId, crop: PixelRange, color: ExternalColor) -> ImageSource {
    ImageSource::External {
        image: image.clone(),
        crop,
        color,
        filter: ImageFilter::Nearest,
    }
}

fn bound(image: &ExternalImageId, texels: &Arc<SampledImage>) -> ExternalPixels {
    [(image.clone(), Arc::clone(texels))].into_iter().collect()
}

#[test]
fn an_external_image_samples_only_the_texels_bound_to_it() -> Result<(), BindingTestFailure> {
    let (image, texels) = (ExternalImageId::unique(), sampled()?);
    let source = external_source(&image, texels.extent().pixel_range(), LINEAR_WORKING);
    assert!(matches!(
        bound(&ExternalImageId::unique(), &texels).handle_of(&source, OutputHeadroom::Unbounded),
        Err(DrawError::UnboundExternalImage(unbound)) if unbound == image
    ));
    assert_eq!(
        bound(&image, &texels)
            .handle_of(&source, OutputHeadroom::Unbounded)?
            .pixels(),
        &texels.decoded(LINEAR_WORKING, OutputHeadroom::Unbounded)?
    );
    Ok(())
}

#[test]
fn an_external_image_decodes_its_texels_in_the_color_its_brush_declares()
-> Result<(), BindingTestFailure> {
    let (image, texels) = (ExternalImageId::unique(), sampled()?);
    let external = bound(&image, &texels);
    let crop = texels.extent().pixel_range();
    let linear = external.handle_of(
        &external_source(&image, crop.clone(), LINEAR_WORKING),
        OutputHeadroom::Unbounded,
    )?;
    let srgb = external.handle_of(
        &external_source(&image, crop, SRGB),
        OutputHeadroom::Unbounded,
    )?;
    assert_eq!(
        srgb.pixels(),
        &texels.decoded(SRGB, OutputHeadroom::Unbounded)?
    );
    assert_ne!(srgb.pixels(), linear.pixels());
    Ok(())
}

#[test]
fn a_decoded_image_samples_its_own_pixels() -> Result<(), BindingTestFailure> {
    let pixels = WorkingImage::transparent(PixelExtent::new(2, 2)?);
    let handle = ImageHandle::new(Arc::new(pixels)).ok_or(BindingTestFailure::NoImageId)?;
    let source = ImageSource::Decoded {
        image: handle.clone(),
        sampling: ImageSampling::Nearest,
    };
    assert_eq!(
        ExternalPixels::default().handle_of(&source, OutputHeadroom::Unbounded)?,
        handle
    );
    Ok(())
}

#[test]
fn a_crop_reaching_past_the_bound_pixels_is_refused() -> Result<(), BindingTestFailure> {
    let image = ExternalImageId::unique();
    let external = bound(&image, &sampled()?);
    let wider_than_bound = PixelRange {
        columns: 1..3,
        rows: 0..2,
    };
    let refusal = CropOutsideExternalImage {
        image: image.clone(),
        columns: 1..3,
        rows: 0..2,
        extent: PixelExtent::new(2, 2)?,
    };
    assert!(matches!(
        external.handle_of(
            &external_source(&image, wider_than_bound, LINEAR_WORKING),
            OutputHeadroom::Unbounded,
        ),
        Err(DrawError::BackendFailed { backend: REFERENCE_BACKEND_NAME, failure })
            if failure.to_string() == refusal.to_string()
    ));
    Ok(())
}
