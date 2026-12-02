// SPDX-License-Identifier: GPL-3.0-only
use super::{
    VulkanTestFailure, output_of, parity_of_drawn, parity_with_reference, record, rect,
    with_test_device, working_of,
};
use lavashell_draw::{
    AffineTransform, CanvasBackend, FramePlanner, FrameSession, HostTarget, ImageBrush,
    ImageHandle, ImageSampling, ImageSource, OutputColorSpace, PixelExtent, PixelRect,
    ReadbackRequest, WorkingImage, WorkingPixel,
};
use std::sync::Arc;

pub(super) fn patterned_image(width: u32, height: u32) -> Result<ImageHandle, VulkanTestFailure> {
    let pixel = |x: u32, y: u32| {
        let alpha = if (x + y).is_multiple_of(3) { 0.55 } else { 1.0 };
        let checker = f64::from((x / 2 + y) % 2);
        WorkingPixel::new([
            alpha * f64::from(x) / f64::from(width),
            alpha * f64::from(y) / f64::from(height),
            alpha * (0.15 + 0.7 * checker),
            alpha,
        ])
    };
    let pixels = (0..height)
        .flat_map(|y| (0..width).map(move |x| pixel(x, y)))
        .collect::<Result<Vec<_>, _>>()?;
    let image = WorkingImage::from_pixels(PixelExtent::new(width, height)?, pixels)?;
    ImageHandle::new(Arc::new(image)).ok_or(VulkanTestFailure::ImageIdsUsedUp)
}

pub(super) fn brush(
    image: &ImageHandle,
    destination: PixelRect,
    sampling: ImageSampling,
) -> ImageBrush {
    ImageBrush {
        image: ImageSource::Decoded {
            image: image.clone(),
            sampling,
        },
        source: PixelRect::from_extent(image.pixels().extent()),
        destination,
    }
}

fn sampling_parity(
    sampling: ImageSampling,
    image: &ImageHandle,
    destinations: [PixelRect; 2],
) -> Result<(), VulkanTestFailure> {
    let rotation = AffineTransform::new([0.94, 0.34, -0.34, 0.94, 30.0, 52.0])?;
    let [upright, rotated] = destinations.map(|destination| brush(image, destination, sampling));
    let mut session = FrameSession::default();
    let scene = record(&mut session, PixelExtent::new(128, 128)?, |draft| {
        draft.draw(|leaf| {
            leaf.draw_image(upright);
            leaf.transformed(rotation, |turned| turned.draw_image(rotated));
        });
    });
    parity_with_reference(scene)?.assert_within_bounds(&format!("{sampling:?} image"));
    Ok(())
}

#[test]
fn vulkan_matches_reference_on_nearest_image_sampling() -> Result<(), VulkanTestFailure> {
    let image = patterned_image(9, 7)?;
    let destinations = [rect(6.3, 5.7, 59.1, 47.2)?, rect(0.0, 0.0, 41.4, 30.1)?];
    sampling_parity(ImageSampling::Nearest, &image, destinations)
}

#[test]
fn vulkan_matches_reference_on_linear_image_sampling() -> Result<(), VulkanTestFailure> {
    let image = patterned_image(9, 7)?;
    let destinations = [rect(6.3, 5.7, 59.1, 47.2)?, rect(0.0, 0.0, 41.4, 30.1)?];
    sampling_parity(ImageSampling::Linear, &image, destinations)
}

#[test]
fn vulkan_matches_reference_on_mipmapped_image_sampling_above_and_below_full_size()
-> Result<(), VulkanTestFailure> {
    let image = patterned_image(83, 61)?;
    let destinations = [rect(4.6, 3.2, 31.1, 22.9)?, rect(0.0, 0.0, 96.3, 70.4)?];
    sampling_parity(ImageSampling::Mipmapped, &image, destinations)
}

#[test]
fn two_surfaces_of_one_device_draw_a_shared_image_like_the_reference_and_keep_it_once_one_retires()
-> Result<(), VulkanTestFailure> {
    let image = patterned_image(83, 61)?;
    let brushes = [
        brush(
            &image,
            rect(4.6, 3.2, 31.1, 22.9)?,
            ImageSampling::Mipmapped,
        ),
        brush(
            &image,
            rect(30.0, 40.0, 126.3, 110.4)?,
            ImageSampling::Linear,
        ),
    ];
    let mut session = FrameSession::default();
    let scene = record(&mut session, PixelExtent::new(128, 128)?, |draft| {
        draft.draw(|leaf| brushes.into_iter().for_each(|brush| leaf.draw_image(brush)));
    });
    let plan = FramePlanner::default().plan(scene)?;
    with_test_device(|test_device| {
        let backend: &mut dyn CanvasBackend<HostTarget> = &mut test_device.backend;
        let space = OutputColorSpace::SrgbRgba8;
        let request = ReadbackRequest::WorkingAndOutputPixels;
        let mut first = HostTarget::new(scene.extent(), space);
        let mut second = HostTarget::new(scene.extent(), space);
        let uploading = backend.execute_plan(&mut first, &plan, request);
        let sharing = backend.execute_plan(&mut second, &plan, request);
        backend.retire(first.key());
        let remaining = backend.execute_plan(&mut second, &plan, request);
        backend.retire(second.key());
        let (uploading, sharing, remaining) = (uploading?, sharing?, remaining?);
        assert!(sharing.metrics.uploaded_bytes < uploading.metrics.uploaded_bytes);
        assert_eq!(
            remaining.metrics.uploaded_bytes,
            sharing.metrics.uploaded_bytes
        );
        for drawn in [&sharing, &remaining] {
            assert_eq!(working_of(drawn)?, working_of(&uploading)?);
            assert_eq!(output_of(drawn)?, output_of(&uploading)?);
        }
        parity_of_drawn(scene, &plan, &uploading)?.assert_within_bounds("shared image");
        Ok(())
    })
}
