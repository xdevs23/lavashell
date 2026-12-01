// SPDX-License-Identifier: GPL-3.0-only
use super::*;
use crate::external_color::{ExternalAlpha, ExternalColor, SampledTransfer};
use crate::geometry::{PixelExtent, PixelRange};
use crate::image::WorkingImage;
use crate::image_brush::{ImageFilter, ImageSampling};
use std::sync::Arc;

const DECODED_BY_THE_HOST: ExternalColor = ExternalColor {
    alpha: ExternalAlpha::Premultiplied,
    transfer: SampledTransfer::Linear,
};

#[derive(Debug, thiserror::Error)]
enum BindingTestFailure {
    #[error(transparent)]
    Draw(#[from] DrawError),
    #[error("the process ran out of image ids")]
    NoImageId,
}

fn handle() -> Result<ImageHandle, BindingTestFailure> {
    let pixels = WorkingImage::transparent(PixelExtent::new(2, 2)?);
    ImageHandle::new(Arc::new(pixels)).ok_or(BindingTestFailure::NoImageId)
}

#[test]
fn an_external_image_samples_the_pixels_bound_to_it_until_it_is_unbound()
-> Result<(), BindingTestFailure> {
    let (image, pixels) = (ExternalImageId::unique(), handle()?);
    let mut external = ExternalPixels::default();
    let source = ImageSource::External {
        image: image.clone(),
        crop: pixels.pixels().extent().pixel_range(),
        color: DECODED_BY_THE_HOST,
        filter: ImageFilter::Nearest,
    };
    assert!(matches!(
        external.handle_of(&source),
        Err(DrawError::UnboundExternalImage(unbound)) if unbound == image
    ));
    external.bind(image.clone(), pixels.clone());
    assert_eq!(external.handle_of(&source)?, &pixels);
    external.unbind(&image);
    assert!(external.handle_of(&source).is_err());
    Ok(())
}

#[test]
fn a_decoded_image_samples_its_own_pixels() -> Result<(), BindingTestFailure> {
    let pixels = handle()?;
    let source = ImageSource::Decoded {
        image: pixels.clone(),
        sampling: ImageSampling::Nearest,
    };
    assert_eq!(ExternalPixels::default().handle_of(&source)?, &pixels);
    Ok(())
}

#[test]
fn a_crop_reaching_past_the_bound_pixels_is_refused() -> Result<(), BindingTestFailure> {
    let (image, pixels) = (ExternalImageId::unique(), handle()?);
    let mut external = ExternalPixels::default();
    external.bind(image.clone(), pixels);
    let wider_than_bound = ImageSource::External {
        image,
        crop: PixelRange {
            columns: 1..3,
            rows: 0..2,
        },
        color: DECODED_BY_THE_HOST,
        filter: ImageFilter::Nearest,
    };
    assert!(matches!(
        external.handle_of(&wider_than_bound),
        Err(DrawError::CropOutsideExternalImage { crop_columns, .. }) if crop_columns == (1..3)
    ));
    Ok(())
}
