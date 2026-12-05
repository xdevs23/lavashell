// SPDX-License-Identifier: GPL-3.0-only
use super::render_target::{assert_like_reference, draw_into_held_target};
use super::{VulkanTestFailure, WORKING_STEP_PER_WRITE, record};
use ash::vk;
use lavashell_draw::{
    CanvasBackend, ColorPrimaries, DrawError, ExecutionPlan, ExternalAlpha, ExternalColor,
    ExternalImageId, FramePlanner, FrameSession, ImageBrush, ImageFilter, ImageHandle, ImageSource,
    OutputColorSpace, PixelExtent, PixelRange, PixelRect, SampledTransfer, TransferFunction,
    WorkingImage, WorkingPixel,
};
use lavashell_test_draw_reference::{HostTarget, ReferenceBackend, ReferencePrecision};
use lavashell_test_vulkan::{ExternalEncoding, upload_external_image};
use lavashell_vulkan::{BoundExternalImage, Device};
use std::ops::RangeInclusive;
use std::sync::Arc;

const CLEAR_AND_IMAGE_WRITES: u32 = 2;
const QUADRANT_SIDE: u32 = 8;

pub(super) struct EncodedImage {
    encoding: ExternalEncoding,
    pub(super) extent: PixelExtent,
    planes: Vec<Vec<u8>>,
}

struct RgbaImage {
    extent: PixelExtent,
    texels: Vec<[u8; 4]>,
}

struct ExternalDraw {
    color: ExternalColor,
    crop: PixelRange,
    source: PixelRect,
    filter: ImageFilter,
    target: PixelExtent,
}

impl EncodedImage {
    pub(super) fn sample_of(encoding: ExternalEncoding) -> Result<Self, VulkanTestFailure> {
        match encoding {
            ExternalEncoding::Rgba8 => Ok(premultiplied_rgba()?.encoded()),
            ExternalEncoding::Ycbcr420TwoPlanes => Self::ycbcr_quadrants(),
        }
    }

    fn ycbcr_quadrants() -> Result<Self, VulkanTestFailure> {
        let extent = PixelExtent::new(2 * QUADRANT_SIDE, 2 * QUADRANT_SIDE)?;
        let chroma = PixelExtent::new(QUADRANT_SIDE, QUADRANT_SIDE)?;
        let lumas = (extent.pixels()).map(|(x, y)| luma_at(x, y)).collect();
        let differences = (chroma.pixels())
            .flat_map(|(x, y)| differences_at(x, y))
            .collect();
        Ok(Self {
            encoding: ExternalEncoding::Ycbcr420TwoPlanes,
            extent,
            planes: vec![lumas, differences],
        })
    }

    pub(super) fn bound(
        &self,
        device: &Arc<Device>,
    ) -> Result<BoundExternalImage, VulkanTestFailure> {
        let extent = vk::Extent2D {
            width: self.extent.width(),
            height: self.extent.height(),
        };
        let planes: Vec<&[u8]> = self.planes.iter().map(Vec::as_slice).collect();
        Ok(upload_external_image(
            device,
            self.encoding,
            extent,
            &planes,
        )?)
    }
}

impl RgbaImage {
    fn new(extent: PixelExtent, texels: &[[u8; 4]]) -> Self {
        Self {
            extent,
            texels: texels.to_vec(),
        }
    }

    fn encoded(&self) -> EncodedImage {
        EncodedImage {
            encoding: ExternalEncoding::Rgba8,
            extent: self.extent,
            planes: vec![self.texels.concat()],
        }
    }

    fn decoded(&self, color: ExternalColor) -> Result<ImageHandle, VulkanTestFailure> {
        let pixels = (self.texels.iter())
            .map(|texel| {
                working_from_sampled(texel.map(|channel| f64::from(channel) / 255.0), color)
            })
            .collect::<Result<Vec<_>, _>>()?;
        let image = WorkingImage::from_pixels(self.extent, pixels)?;
        ImageHandle::new(Arc::new(image)).ok_or(VulkanTestFailure::ImageIdsUsedUp)
    }
}

fn premultiplied_rgba() -> Result<RgbaImage, VulkanTestFailure> {
    let texels: Vec<_> = (0..4u8)
        .flat_map(|y| {
            (0..4u8).map(move |x| {
                let alpha = [255, 128, 64][usize::from((x + y) % 3)];
                [alpha / 3 * x, alpha / 3 * y, alpha / 2, alpha]
            })
        })
        .collect();
    Ok(RgbaImage::new(PixelExtent::new(4, 4)?, &texels))
}

fn quadrant_colour(column: u32, row: u32) -> [u8; 3] {
    match (column, row) {
        (0, 0) => [120, 90, 170],
        (_, 0) => [180, 150, 100],
        (0, _) => [70, 130, 128],
        _ => [150, 100, 110],
    }
}

fn luma_at(x: u32, y: u32) -> u8 {
    let [luma, ..] = quadrant_colour(x / QUADRANT_SIDE, y / QUADRANT_SIDE);
    luma
}

fn differences_at(x: u32, y: u32) -> [u8; 2] {
    let chroma_side = QUADRANT_SIDE / 2;
    let [_luma_lies_in_the_other_plane, blue, red] =
        quadrant_colour(x / chroma_side, y / chroma_side);
    [blue, red]
}

// https://www.itu.int/rec/R-REC-BT.709
fn bt709_narrow_to_rgb(luma: u8, [blue_difference, red_difference]: [u8; 2]) -> [f64; 3] {
    const RED_WEIGHT: f64 = 0.2126;
    const BLUE_WEIGHT: f64 = 0.0722;
    let luma = (f64::from(luma) - 16.0) / 219.0;
    let blue_difference = (f64::from(blue_difference) - 128.0) / 224.0;
    let red_difference = (f64::from(red_difference) - 128.0) / 224.0;
    let red = luma + 2.0 * (1.0 - RED_WEIGHT) * red_difference;
    let blue = luma + 2.0 * (1.0 - BLUE_WEIGHT) * blue_difference;
    let green = (luma - RED_WEIGHT * red - BLUE_WEIGHT * blue) / (1.0 - RED_WEIGHT - BLUE_WEIGHT);
    [red, green, blue]
}

fn working_from_sampled(
    [red, green, blue, sampled_alpha]: [f64; 4],
    color: ExternalColor,
) -> Result<WorkingPixel, VulkanTestFailure> {
    let (encoded, alpha) = match color.alpha {
        ExternalAlpha::Premultiplied => (
            [red, green, blue].map(|channel| channel / sampled_alpha),
            sampled_alpha,
        ),
        ExternalAlpha::Undefined => ([red, green, blue], 1.0),
    };
    let linear = encoded.map(|channel| match color.transfer {
        SampledTransfer::Srgb => TransferFunction::Srgb.decode(channel),
        SampledTransfer::Linear => channel,
    });
    let [r, g, b] = (ColorPrimaries::Srgb.to_primaries(ColorPrimaries::Rec2020)).mul_vec(linear);
    Ok(WorkingPixel::new([r * alpha, g * alpha, b * alpha, alpha])?)
}

fn working_bounds_of_decodings(lumas: &[u8], differences: &[[u8; 2]]) -> [(f64, f64); 3] {
    let decodings: Vec<_> = (lumas.iter())
        .flat_map(|&luma| (differences.iter()).map(move |&pair| bt709_narrow_to_rgb(luma, pair)))
        .collect();
    let linear_bound = |extreme: fn(f64, f64) -> f64, start: f64| -> [f64; 3] {
        std::array::from_fn(|channel| {
            let encoded =
                (decodings.iter()).fold(start, |bound, decoded| extreme(bound, decoded[channel]));
            TransferFunction::Srgb.decode(encoded)
        })
    };
    let (low, high) = (
        linear_bound(f64::min, f64::INFINITY),
        linear_bound(f64::max, f64::NEG_INFINITY),
    );
    let gamut = ColorPrimaries::Srgb.to_primaries(ColorPrimaries::Rec2020);
    gamut.rows().map(|row| {
        (row.iter().zip(low.iter().zip(high))).fold(
            (0.0, 0.0),
            |(least, most), (weight, (low, high))| {
                let (from_low, from_high) = (weight * low, weight * high);
                (
                    least + from_low.min(from_high),
                    most + from_low.max(from_high),
                )
            },
        )
    })
}

fn texels_within_one_of(texel: u32, last: u32) -> RangeInclusive<u32> {
    texel.saturating_sub(1)..=(texel + 1).min(last)
}

fn lies_within_the_decodings_its_reconstruction_reaches(
    drawn: &WorkingImage,
    (x, y): (u32, u32),
) -> bool {
    let (last_luma, last_chroma) = (2 * QUADRANT_SIDE - 1, QUADRANT_SIDE - 1);
    let lumas: Vec<_> = (texels_within_one_of(y / 2, last_luma))
        .flat_map(|row| {
            texels_within_one_of(x / 2, last_luma).map(move |column| luma_at(column, row))
        })
        .collect();
    let differences: Vec<_> = (texels_within_one_of(y / 4, last_chroma))
        .flat_map(|row| {
            texels_within_one_of(x / 4, last_chroma).map(move |column| differences_at(column, row))
        })
        .collect();
    let step = |value: f64| {
        WORKING_STEP_PER_WRITE * f64::from(CLEAR_AND_IMAGE_WRITES) * value.abs().max(1.0)
    };
    let pixel = drawn.pixel(x, y);
    let colour_within = (pixel.color_channels().into_iter())
        .zip(working_bounds_of_decodings(&lumas, &differences))
        .all(|(channel, (low, high))| low - step(low) <= channel && channel <= high + step(high));
    colour_within && (pixel.alpha() - 1.0).abs() <= step(1.0)
}

fn external_plan(
    image: &ExternalImageId,
    draw: &ExternalDraw,
) -> Result<ExecutionPlan, VulkanTestFailure> {
    let brush = ImageBrush {
        image: ImageSource::External {
            image: image.clone(),
            crop: draw.crop.clone(),
            color: draw.color,
            filter: draw.filter,
        },
        source: draw.source,
        destination: PixelRect::from_extent(draw.target),
    };
    let mut session = FrameSession::default();
    let scene = record(&mut session, draw.target, |draft| {
        draft.draw(|leaf| leaf.draw_image(brush));
    });
    Ok(FramePlanner::default().plan(scene)?)
}

fn drawn_on_vulkan(
    encoded: &EncodedImage,
    draw: &ExternalDraw,
) -> Result<WorkingImage, VulkanTestFailure> {
    let image = ExternalImageId::unique();
    let plan = external_plan(&image, draw)?;
    draw_into_held_target(draw.target, [0.0; 4], |backend, held| {
        held.draw(|target| {
            encoded
                .bound(target.device())
                .map(|bound| target.bind_external(image, bound))
        })??;
        let _drawn_frame = held.draw(|target| backend.execute_plan(target, &plan))??;
        held.working()
    })
}

fn drawn_on_reference(
    decoded: ImageHandle,
    draw: &ExternalDraw,
) -> Result<WorkingImage, VulkanTestFailure> {
    let image = ExternalImageId::unique();
    let plan = external_plan(&image, draw)?;
    let mut host = HostTarget::new(draw.target, OutputColorSpace::WorkingRgba16F);
    host.external_mut().bind(image, decoded);
    let mut reference = ReferenceBackend::new(ReferencePrecision::WorkingRgba16F);
    let _reference_frame = reference.execute_plan(&mut host, &plan)?;
    Ok(host.working().clone())
}

fn assert_rgba_like_reference(
    rgba: &RgbaImage,
    draw: &ExternalDraw,
) -> Result<(), VulkanTestFailure> {
    let drawn = drawn_on_vulkan(&rgba.encoded(), draw)?;
    let reference = drawn_on_reference(rgba.decoded(draw.color)?, draw)?;
    assert_like_reference(&drawn, &reference, CLEAR_AND_IMAGE_WRITES);
    Ok(())
}

pub(super) const fn srgb_encoded(alpha: ExternalAlpha) -> ExternalColor {
    ExternalColor {
        alpha,
        transfer: SampledTransfer::Srgb,
    }
}

fn whole_image_at_twice_its_size(
    extent: PixelExtent,
    filter: ImageFilter,
    alpha: ExternalAlpha,
) -> Result<ExternalDraw, VulkanTestFailure> {
    Ok(ExternalDraw {
        color: srgb_encoded(alpha),
        crop: extent.pixel_range(),
        source: PixelRect::from_extent(extent),
        filter,
        target: PixelExtent::new(extent.width() * 2, extent.height() * 2)?,
    })
}

#[test]
fn vulkan_matches_reference_on_an_external_rgba_image_of_each_alpha_kind_with_each_sampling()
-> Result<(), VulkanTestFailure> {
    let rgba = premultiplied_rgba()?;
    for filter in ImageFilter::ALL {
        for alpha in ExternalAlpha::ALL {
            let draw = whole_image_at_twice_its_size(rgba.extent, filter, alpha)?;
            assert_rgba_like_reference(&rgba, &draw)?;
        }
    }
    Ok(())
}

#[test]
fn vulkan_filters_an_external_rgba_image_between_its_decoded_texels_as_the_reference_does()
-> Result<(), VulkanTestFailure> {
    let black_and_white = RgbaImage::new(
        PixelExtent::new(2, 1)?,
        &[[0, 0, 0, 255], [255, 255, 255, 255]],
    );
    let draw = whole_image_at_twice_its_size(
        black_and_white.extent,
        ImageFilter::Linear,
        ExternalAlpha::Undefined,
    )?;
    assert_rgba_like_reference(&black_and_white, &draw)
}

#[test]
fn vulkan_draws_each_pixel_of_an_external_ycbcr_image_within_the_decodings_its_chroma_reconstruction_reaches()
-> Result<(), VulkanTestFailure> {
    let encoded = EncodedImage::ycbcr_quadrants()?;
    for filter in ImageFilter::ALL {
        let draw = whole_image_at_twice_its_size(encoded.extent, filter, ExternalAlpha::Undefined)?;
        let drawn = drawn_on_vulkan(&encoded, &draw)?;
        let outside: Vec<_> = (draw.target.pixels())
            .filter(|&pixel| !lies_within_the_decodings_its_reconstruction_reaches(&drawn, pixel))
            .collect();
        assert!(
            outside.is_empty(),
            "{filter:?}: these pixels lie outside every decoding their chroma reconstruction reaches: {outside:?}"
        );
    }
    Ok(())
}

#[test]
fn vulkan_samples_a_cropped_frame_only_inside_its_crop() -> Result<(), VulkanTestFailure> {
    let inside = [200, 40, 40, 255];
    let rgba = RgbaImage::new(
        PixelExtent::new(4, 1)?,
        &[[0, 0, 0, 255], inside, inside, [255, 255, 255, 255]],
    );
    for filter in ImageFilter::ALL {
        let draw = ExternalDraw {
            color: srgb_encoded(ExternalAlpha::Premultiplied),
            crop: PixelRange {
                columns: 1..3,
                rows: 0..1,
            },
            source: PixelRect::from_edges(1.0, 0.0, 3.0, 1.0)?,
            filter,
            target: PixelExtent::new(4, 1)?,
        };
        let drawn = drawn_on_vulkan(&rgba.encoded(), &draw)?;
        let reference = drawn_on_reference(rgba.decoded(draw.color)?, &draw)?;
        assert_like_reference(&drawn, &reference, CLEAR_AND_IMAGE_WRITES);
        let filled = drawn.pixel(0, 0);
        assert!(
            drawn.pixels().iter().all(|&pixel| pixel == filled),
            "{filter:?}: the crop of one colour drew pixels of another"
        );
    }
    Ok(())
}

#[test]
fn an_external_image_bound_for_one_frame_of_a_kept_render_target_is_unbound_in_the_next()
-> Result<(), VulkanTestFailure> {
    let rgba = premultiplied_rgba()?;
    let draw = whole_image_at_twice_its_size(
        rgba.extent,
        ImageFilter::Nearest,
        ExternalAlpha::Premultiplied,
    )?;
    let image = ExternalImageId::unique();
    let plan = external_plan(&image, &draw)?;
    let refusal = draw_into_held_target(draw.target, [0.0; 4], |backend, held| {
        held.draw(|target| {
            (rgba.encoded().bound(target.device()))
                .map(|bound| target.bind_external(image.clone(), bound))
        })??;
        let _bound_frame = held.draw(|target| backend.execute_plan(target, &plan))??;
        Ok(held
            .draw(|target| backend.execute_plan(target, &plan))?
            .err())
    })?;
    assert!(matches!(
        refusal,
        Some(DrawError::UnboundExternalImage(unbound)) if unbound == image
    ));
    Ok(())
}
