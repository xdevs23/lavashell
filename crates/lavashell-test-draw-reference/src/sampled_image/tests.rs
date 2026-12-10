// SPDX-License-Identifier: GPL-3.0-only
use super::*;
use lavashell_draw::{HDR_REFERENCE_WHITE_NITS, PositiveScalar};

// https://www.itu.int/rec/R-REC-BT.2100
const PQ_SIGNALS_OF_NITS: [(f64, f64); 4] = [
    (0.149_945_732_100_180_22, 1.0),
    (0.580_688_881_041_610_9, 203.0),
    (0.751_827_096_247_041, 1000.0),
    (1.0, 10_000.0),
];

// https://www.itu.int/pub/R-REP-BT.2408
const HLG_REFERENCE_WHITE_SIGNAL: f64 = 0.75;

// https://www.itu.int/rec/R-REC-BT.2100
const HLG_PEAK_NITS: f64 = 1000.0;

// https://www.color.org/chardata/rgb/DisplayP3.xalter
// https://www.itu.int/rec/R-REC-BT.2020
const REC2020_FROM_DISPLAY_P3_RED: [f64; 3] = [0.753_833_03, 0.045_743_85, -0.001_210_34];

const F16_STEP_ABOVE_ONE: f64 = 1.0 / 1024.0;

fn color(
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

fn decoded(texel: [f64; 4], color: ExternalColor) -> Result<[f64; 4], DrawError> {
    let image = SampledImage::new(PixelExtent::new(1, 1)?, vec![texel])?
        .decoded(color, OutputHeadroom::Unbounded)?;
    Ok(image.pixel(0, 0).channels())
}

fn assert_near(actual: [f64; 4], expected: [f64; 4], tolerance: f64) {
    let off = (actual.iter().zip(expected))
        .any(|(actual, expected)| (actual - expected).abs() > tolerance);
    assert!(
        !off,
        "decoded {actual:?}, expected {expected:?} within {tolerance}"
    );
}

#[test]
fn linear_rec2020_texels_decode_to_themselves() -> Result<(), DrawError> {
    let texel = [0.1, 0.4, 0.3, 0.5];
    let linear = color(
        ColorPrimaries::Rec2020,
        SampledTransfer::Linear,
        ExternalAlpha::Premultiplied,
    );
    assert_near(decoded(texel, linear)?, texel, 1e-15);
    Ok(())
}

#[test]
fn display_p3_red_decodes_to_its_rec2020_coordinates() -> Result<(), DrawError> {
    let p3 = color(
        ColorPrimaries::DisplayP3,
        SampledTransfer::Srgb,
        ExternalAlpha::Undefined,
    );
    let [red, green, blue] = REC2020_FROM_DISPLAY_P3_RED;
    assert_near(
        decoded([1.0, 0.0, 0.0, 1.0], p3)?,
        [red, green, blue, 1.0],
        1e-8,
    );
    Ok(())
}

#[test]
fn pq_signals_decode_to_their_nits_over_reference_white() -> Result<(), DrawError> {
    let pq = color(
        ColorPrimaries::Rec2020,
        SampledTransfer::Pq,
        ExternalAlpha::Undefined,
    );
    for (signal, nits) in PQ_SIGNALS_OF_NITS {
        let working = nits / HDR_REFERENCE_WHITE_NITS;
        let expected = [working, working, working, 1.0];
        assert_near(decoded([signal; 4], pq)?, expected, working * 1e-9);
    }
    Ok(())
}

#[test]
fn hlg_reference_white_decodes_to_one_within_a_half_float_step() -> Result<(), DrawError> {
    let hlg = color(
        ColorPrimaries::Rec2020,
        SampledTransfer::Hlg,
        ExternalAlpha::Undefined,
    );
    let white = decoded([HLG_REFERENCE_WHITE_SIGNAL; 4], hlg)?;
    assert_near(white, [1.0; 4], F16_STEP_ABOVE_ONE);
    Ok(())
}

#[test]
fn hlg_peak_white_decodes_to_the_peak_of_the_reference_display() -> Result<(), DrawError> {
    let hlg = color(
        ColorPrimaries::Rec2020,
        SampledTransfer::Hlg,
        ExternalAlpha::Undefined,
    );
    let peak = HLG_PEAK_NITS / HDR_REFERENCE_WHITE_NITS;
    assert_near(
        decoded([1.0; 4], hlg)?,
        [peak, peak, peak, 1.0],
        peak * 1e-7,
    );
    Ok(())
}

#[test]
fn straight_half_red_decodes_like_premultiplied_half_red() -> Result<(), DrawError> {
    for primaries in ColorPrimaries::ALL {
        for transfer in SampledTransfer::ALL {
            let straight = decoded(
                [1.0, 0.0, 0.0, 0.5],
                color(primaries, transfer, ExternalAlpha::Straight),
            )?;
            let premultiplied = decoded(
                [0.5, 0.0, 0.0, 0.5],
                color(primaries, transfer, ExternalAlpha::Premultiplied),
            )?;
            assert_near(straight, premultiplied, 1e-15);
        }
    }
    Ok(())
}

#[test]
fn undefined_alpha_draws_the_sampled_colour_opaque() -> Result<(), DrawError> {
    for primaries in ColorPrimaries::ALL {
        for transfer in SampledTransfer::ALL {
            let opaque = decoded(
                [0.3, 0.6, 0.9, 1.0],
                color(primaries, transfer, ExternalAlpha::Straight),
            )?;
            let ignored = decoded(
                [0.3, 0.6, 0.9, 0.25],
                color(primaries, transfer, ExternalAlpha::Undefined),
            )?;
            assert_near(ignored, opaque, 1e-15);
        }
    }
    Ok(())
}

#[test]
fn every_colour_keeps_an_opaque_achromatic_texel_opaque_and_achromatic() -> Result<(), DrawError> {
    for primaries in ColorPrimaries::ALL {
        for transfer in SampledTransfer::ALL {
            for alpha in ExternalAlpha::ALL {
                for level in [0.0, 0.25, 0.5, 0.75, 1.0] {
                    let [red, green, blue, opacity] = decoded(
                        [level, level, level, 1.0],
                        color(primaries, transfer, alpha),
                    )?;
                    let tolerance = red.abs().max(1.0) * 1e-12;
                    assert!(
                        (red - green).abs() <= tolerance
                            && (red - blue).abs() <= tolerance
                            && (opacity - 1.0).abs() <= f64::EPSILON,
                        "{primaries:?} {transfer:?} {alpha:?} turned opaque grey {level} into \
                         {red}, {green}, {blue}, {opacity}"
                    );
                }
            }
        }
    }
    Ok(())
}

#[test]
fn texels_of_another_count_than_the_extent_are_refused() -> Result<(), DrawError> {
    let extent = PixelExtent::new(2, 1)?;
    assert!(matches!(
        SampledImage::new(extent, vec![[0.0; 4]]),
        Err(DrawError::PixelBufferLength {
            expected: 2,
            actual: 1
        })
    ));
    Ok(())
}

#[test]
fn a_premultiplied_hlg_texel_brighter_than_its_alpha_decodes_like_its_full_signal()
-> Result<(), DrawError> {
    let alpha = 1.0 / 255.0;
    let overbright = decoded(
        [1.0, 0.0, 0.0, alpha],
        color(
            ColorPrimaries::Rec2020,
            SampledTransfer::Hlg,
            ExternalAlpha::Premultiplied,
        ),
    )?;
    let full_signal = decoded(
        [1.0, 0.0, 0.0, alpha],
        color(
            ColorPrimaries::Rec2020,
            SampledTransfer::Hlg,
            ExternalAlpha::Straight,
        ),
    )?;
    assert_near(overbright, full_signal, 1e-15);
    Ok(())
}

#[test]
fn hlg_signals_beyond_peak_white_decode_like_peak_white() -> Result<(), DrawError> {
    let hlg = color(
        ColorPrimaries::Rec2020,
        SampledTransfer::Hlg,
        ExternalAlpha::Undefined,
    );
    let peak_white = decoded([1.0; 4], hlg)?;
    for signal in [20.0, 100.0, 65504.0] {
        assert_near(
            decoded([signal, signal, signal, 1.0], hlg)?,
            peak_white,
            1e-15,
        );
    }
    Ok(())
}

#[test]
fn decoding_for_sdr_headroom_tone_maps_pq_hlg_and_extended_linear_while_leaving_sdr_unchanged()
-> Result<(), DrawError> {
    let extent = PixelExtent::new(1, 1)?;
    let sdr_headroom = OutputHeadroom::Bounded(PositiveScalar::ONE);
    let srgb = color(
        ColorPrimaries::Srgb,
        SampledTransfer::Srgb,
        ExternalAlpha::Undefined,
    );
    let srgb_image = SampledImage::new(extent, vec![[0.8, 0.5, 0.2, 1.0]])?;
    assert_eq!(
        srgb_image.decoded(srgb, sdr_headroom)?,
        srgb_image.decoded(srgb, OutputHeadroom::Unbounded)?
    );

    let pq = color(
        ColorPrimaries::Rec2020,
        SampledTransfer::Pq,
        ExternalAlpha::Undefined,
    );
    let pq_203 = SampledImage::new(extent, vec![[PQ_SIGNALS_OF_NITS[1].0; 4]])?
        .decoded(pq, sdr_headroom)?
        .pixel(0, 0)
        .channels()[0];
    let pq_1000 = SampledImage::new(extent, vec![[PQ_SIGNALS_OF_NITS[2].0; 4]])?
        .decoded(pq, sdr_headroom)?
        .pixel(0, 0)
        .channels()[0];
    let pq_10000 = SampledImage::new(extent, vec![[PQ_SIGNALS_OF_NITS[3].0; 4]])?
        .decoded(pq, sdr_headroom)?
        .pixel(0, 0)
        .channels()[0];
    assert!(pq_203 < pq_1000 && pq_1000 < pq_10000);
    assert!((pq_10000 - 1.0).abs() < 1e-12);

    let hlg = color(
        ColorPrimaries::Rec2020,
        SampledTransfer::Hlg,
        ExternalAlpha::Undefined,
    );
    let hlg_mid = SampledImage::new(extent, vec![[0.5; 4]])?
        .decoded(hlg, sdr_headroom)?
        .pixel(0, 0)
        .channels()[0];
    let hlg_white = SampledImage::new(extent, vec![[HLG_REFERENCE_WHITE_SIGNAL; 4]])?
        .decoded(hlg, sdr_headroom)?
        .pixel(0, 0)
        .channels()[0];
    let hlg_peak = SampledImage::new(extent, vec![[1.0; 4]])?
        .decoded(hlg, sdr_headroom)?
        .pixel(0, 0)
        .channels()[0];
    assert!(hlg_mid < hlg_white && hlg_white < hlg_peak);
    assert!((hlg_peak - 1.0).abs() < 1e-12);

    let linear = color(
        ColorPrimaries::Rec2020,
        SampledTransfer::Linear,
        ExternalAlpha::Undefined,
    );
    let linear_sdr = SampledImage::new(extent, vec![[0.5, 0.25, 0.1, 1.0]])?;
    assert_eq!(
        linear_sdr
            .decoded(linear, sdr_headroom)?
            .pixel(0, 0)
            .channels()
            .map(f64::to_bits),
        linear_sdr
            .decoded(linear, OutputHeadroom::Unbounded)?
            .pixel(0, 0)
            .channels()
            .map(f64::to_bits)
    );
    let linear_hdr_red = SampledImage::new(extent, vec![[5.0, 0.0, 0.0, 1.0]])?
        .decoded(linear, sdr_headroom)?
        .pixel(0, 0)
        .channels();
    assert_near(linear_hdr_red, [1.0, 0.0, 0.0, 1.0], 1e-12);
    Ok(())
}
