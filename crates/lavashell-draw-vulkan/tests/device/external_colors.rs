// SPDX-License-Identifier: GPL-3.0-only
use super::VulkanTestFailure;
use super::external_images::{
    CLEAR_AND_IMAGE_WRITES, RgbaImage, drawn_on_reference, drawn_on_vulkan,
    whole_image_at_twice_its_size,
};
use lavashell_draw::{
    ColorPrimaries, ExternalAlpha, ExternalColor, ImageFilter, PixelExtent, SampledTransfer,
    WorkingImage, WorkingPixel,
};
use lavashell_test_draw_reference::to_f16_bits;

// https://www.itu.int/rec/R-REC-BT.2100
const PQ_CODES_OF_NITS: [(u16, f64); 5] = [
    (9827, 1.0),
    (38055, 203.0),
    (49271, 1000.0),
    (59150, 4000.0),
    (u16::MAX, 10_000.0),
];

// https://www.itu.int/pub/R-REP-BT.2408
const HLG_REFERENCE_WHITE_CODE: u16 = 49151;

const HLG_CODES: [u16; 4] = [16384, 32768, HLG_REFERENCE_WHITE_CODE, u16::MAX];

struct DrawnBothWays {
    vulkan: WorkingImage,
    reference: WorkingImage,
}

const fn color(
    primaries: ColorPrimaries,
    transfer: SampledTransfer,
    alpha: ExternalAlpha,
) -> ExternalColor {
    ExternalColor {
        primaries,
        transfer,
        alpha,
    }
}

fn drawn_both_ways(
    rgba: &RgbaImage,
    color: ExternalColor,
) -> Result<DrawnBothWays, VulkanTestFailure> {
    filtered_both_ways(rgba, ImageFilter::Nearest, color)
}

fn filtered_both_ways(
    rgba: &RgbaImage,
    filter: ImageFilter,
    color: ExternalColor,
) -> Result<DrawnBothWays, VulkanTestFailure> {
    let draw = whole_image_at_twice_its_size(rgba.extent, filter, color)?;
    Ok(DrawnBothWays {
        vulkan: drawn_on_vulkan(&rgba.encoded(), &draw)?,
        reference: drawn_on_reference(rgba.sampled()?, &draw)?,
    })
}

fn half_float_order(value: f64) -> Result<i32, VulkanTestFailure> {
    let [bits, ..] = to_f16_bits(WorkingPixel::new([value; 4])?)?;
    let magnitude = i32::from(bits & 0x7fff);
    Ok(if bits & 0x8000 == 0 {
        magnitude
    } else {
        -magnitude
    })
}

fn half_float_steps_between(drawn: f64, expected: f64) -> Result<u32, VulkanTestFailure> {
    Ok(half_float_order(drawn)?.abs_diff(half_float_order(expected)?))
}

fn assert_within_one_half_float_step(
    drawn: &WorkingImage,
    expected: impl Fn(u32, u32) -> [f64; 4],
    case: &str,
) -> Result<(), VulkanTestFailure> {
    assert_within_half_float_steps(drawn, expected, 1, case)
}

fn assert_within_half_float_steps(
    drawn: &WorkingImage,
    expected: impl Fn(u32, u32) -> [f64; 4],
    allowed: u32,
    case: &str,
) -> Result<(), VulkanTestFailure> {
    for (x, y) in drawn.extent().pixels() {
        let (pixel, wanted) = (drawn.pixel(x, y).channels(), expected(x, y));
        for (channel, wanted) in pixel.into_iter().zip(wanted) {
            let steps = half_float_steps_between(channel, wanted)?;
            assert!(
                steps <= allowed,
                "{case}: pixel ({x}, {y}) is {pixel:?}, {steps} half-float steps from {wanted:?}"
            );
        }
    }
    Ok(())
}

fn assert_vulkan_like_reference(
    drawn: &DrawnBothWays,
    case: &str,
) -> Result<(), VulkanTestFailure> {
    let reference = &drawn.reference;
    assert_within_half_float_steps(
        &drawn.vulkan,
        |x, y| reference.pixel(x, y).channels(),
        CLEAR_AND_IMAGE_WRITES,
        case,
    )
}

fn grey_of_shorts(code: u16) -> Result<RgbaImage, VulkanTestFailure> {
    Ok(RgbaImage::of_shorts(
        PixelExtent::new(1, 1)?,
        &[[code, code, code, u16::MAX]],
    ))
}

#[test]
fn vulkan_draws_display_p3_red_at_its_rec2020_coordinates_like_the_reference()
-> Result<(), VulkanTestFailure> {
    let red = RgbaImage::of_bytes(PixelExtent::new(1, 1)?, &[[255, 0, 0, 255]]);
    let p3 = color(
        ColorPrimaries::DisplayP3,
        SampledTransfer::Srgb,
        ExternalAlpha::Undefined,
    );
    assert_vulkan_like_reference(&drawn_both_ways(&red, p3)?, "Display P3 red")
}

#[test]
fn vulkan_draws_linear_rec2020_texels_unchanged_like_the_reference() -> Result<(), VulkanTestFailure>
{
    let texel = [16384, 32768, 49152, u16::MAX];
    let rgba = RgbaImage::of_shorts(PixelExtent::new(1, 1)?, &[texel]);
    let linear = color(
        ColorPrimaries::Rec2020,
        SampledTransfer::Linear,
        ExternalAlpha::Premultiplied,
    );
    let drawn = drawn_both_ways(&rgba, linear)?;
    assert_vulkan_like_reference(&drawn, "linear Rec.2020")?;
    let unchanged = texel.map(|code| f64::from(code) / f64::from(u16::MAX));
    assert_within_one_half_float_step(&drawn.vulkan, |_, _| unchanged, "linear Rec.2020")
}

#[test]
fn vulkan_draws_srgb_white_as_working_white_like_the_reference() -> Result<(), VulkanTestFailure> {
    let white = RgbaImage::of_bytes(PixelExtent::new(1, 1)?, &[[255; 4]]);
    let srgb = color(
        ColorPrimaries::Srgb,
        SampledTransfer::Srgb,
        ExternalAlpha::Premultiplied,
    );
    let drawn = drawn_both_ways(&white, srgb)?;
    assert_vulkan_like_reference(&drawn, "sRGB white")?;
    assert_within_one_half_float_step(&drawn.vulkan, |_, _| [1.0; 4], "sRGB white")
}

#[test]
fn vulkan_decodes_pq_signals_to_their_nits_over_reference_white_like_the_reference()
-> Result<(), VulkanTestFailure> {
    let pq = color(
        ColorPrimaries::Rec2020,
        SampledTransfer::Pq,
        ExternalAlpha::Undefined,
    );
    for (code, nits) in PQ_CODES_OF_NITS {
        let case = format!("PQ code {code} of {nits} nits");
        let drawn = drawn_both_ways(&grey_of_shorts(code)?, pq)?;
        assert_vulkan_like_reference(&drawn, &case)?;
    }
    let reference_white = drawn_both_ways(&grey_of_shorts(38055)?, pq)?;
    assert_within_one_half_float_step(&reference_white.vulkan, |_, _| [1.0; 4], "PQ 203 nits")
}

#[test]
fn vulkan_decodes_hlg_signals_through_the_reference_display_like_the_reference()
-> Result<(), VulkanTestFailure> {
    let hlg = color(
        ColorPrimaries::Rec2020,
        SampledTransfer::Hlg,
        ExternalAlpha::Undefined,
    );
    for code in HLG_CODES {
        let drawn = drawn_both_ways(&grey_of_shorts(code)?, hlg)?;
        assert_vulkan_like_reference(&drawn, &format!("HLG code {code}"))?;
    }
    let reference_white = drawn_both_ways(&grey_of_shorts(HLG_REFERENCE_WHITE_CODE)?, hlg)?;
    assert_within_one_half_float_step(&reference_white.vulkan, |_, _| [1.0; 4], "HLG 75%")
}

#[test]
fn vulkan_draws_straight_half_red_like_premultiplied_half_red_and_the_reference()
-> Result<(), VulkanTestFailure> {
    let extent = PixelExtent::new(1, 1)?;
    let straight = drawn_both_ways(
        &RgbaImage::of_bytes(extent, &[[255, 0, 0, 128]]),
        color(
            ColorPrimaries::Srgb,
            SampledTransfer::Srgb,
            ExternalAlpha::Straight,
        ),
    )?;
    let premultiplied = drawn_both_ways(
        &RgbaImage::of_bytes(extent, &[[128, 0, 0, 128]]),
        color(
            ColorPrimaries::Srgb,
            SampledTransfer::Srgb,
            ExternalAlpha::Premultiplied,
        ),
    )?;
    assert_vulkan_like_reference(&straight, "straight half red")?;
    assert_vulkan_like_reference(&premultiplied, "premultiplied half red")?;
    let premultiplied = &premultiplied.vulkan;
    assert_within_one_half_float_step(
        &straight.vulkan,
        |x, y| premultiplied.pixel(x, y).channels(),
        "straight against premultiplied half red",
    )
}

#[test]
fn vulkan_matches_the_reference_for_every_primaries_transfer_and_alpha()
-> Result<(), VulkanTestFailure> {
    let texels = [
        [0, 0, 0, 0],
        [65535, 32768, 0, 65535],
        [8192, 40000, 60000, 49152],
        [30000, 30000, 30000, 16384],
    ];
    let rgba = RgbaImage::of_shorts(PixelExtent::new(2, 2)?, &texels);
    for primaries in ColorPrimaries::ALL {
        for transfer in SampledTransfer::ALL {
            for alpha in ExternalAlpha::ALL {
                let drawn = drawn_both_ways(&rgba, color(primaries, transfer, alpha))?;
                assert_vulkan_like_reference(
                    &drawn,
                    &format!("{primaries:?} {transfer:?} {alpha:?}"),
                )?;
            }
        }
    }
    Ok(())
}

#[test]
fn vulkan_decodes_a_premultiplied_hlg_texel_brighter_than_its_alpha_like_its_full_signal()
-> Result<(), VulkanTestFailure> {
    let texel = RgbaImage::of_bytes(PixelExtent::new(1, 1)?, &[[255, 0, 0, 1]]);
    let overbright = drawn_both_ways(
        &texel,
        color(
            ColorPrimaries::Rec2020,
            SampledTransfer::Hlg,
            ExternalAlpha::Premultiplied,
        ),
    )?;
    let full_signal = drawn_both_ways(
        &texel,
        color(
            ColorPrimaries::Rec2020,
            SampledTransfer::Hlg,
            ExternalAlpha::Straight,
        ),
    )?;
    assert_vulkan_like_reference(&overbright, "premultiplied HLG red over alpha")?;
    assert_vulkan_like_reference(&full_signal, "straight HLG red")?;
    let full_signal = &full_signal.vulkan;
    assert_within_one_half_float_step(
        &overbright.vulkan,
        |x, y| full_signal.pixel(x, y).channels(),
        "premultiplied HLG red over alpha against straight HLG red",
    )
}

#[test]
fn vulkan_decodes_hlg_half_floats_beyond_peak_white_like_peak_white()
-> Result<(), VulkanTestFailure> {
    let hlg = color(
        ColorPrimaries::Rec2020,
        SampledTransfer::Hlg,
        ExternalAlpha::Undefined,
    );
    let extent = PixelExtent::new(1, 1)?;
    let beyond = drawn_both_ways(
        &RgbaImage::of_half_floats(extent, &[[20.0, 100.0, 65504.0, 1.0]])?,
        hlg,
    )?;
    let peak_white = drawn_both_ways(&RgbaImage::of_half_floats(extent, &[[1.0; 4]])?, hlg)?;
    assert_vulkan_like_reference(&beyond, "HLG half floats beyond peak white")?;
    assert_vulkan_like_reference(&peak_white, "HLG peak white")?;
    let peak_white = &peak_white.vulkan;
    assert_within_one_half_float_step(
        &beyond.vulkan,
        |x, y| peak_white.pixel(x, y).channels(),
        "HLG half floats beyond peak white against peak white",
    )
}

#[test]
fn vulkan_filters_between_decoded_texels_like_the_reference() -> Result<(), VulkanTestFailure> {
    let texels = [
        [0, 0, 0, 0],
        [65535, 32768, 0, 65535],
        [8192, 40000, 60000, 49152],
        [30000, 30000, 30000, 16384],
    ];
    let rgba = RgbaImage::of_shorts(PixelExtent::new(2, 2)?, &texels);
    for transfer in [
        SampledTransfer::Srgb,
        SampledTransfer::Pq,
        SampledTransfer::Hlg,
    ] {
        for alpha in ExternalAlpha::ALL {
            let linear = color(ColorPrimaries::Rec2020, transfer, alpha);
            let drawn = filtered_both_ways(&rgba, ImageFilter::Linear, linear)?;
            assert_vulkan_like_reference(
                &drawn,
                &format!("linear filtering {transfer:?} {alpha:?}"),
            )?;
        }
    }
    Ok(())
}
