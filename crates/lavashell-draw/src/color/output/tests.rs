// SPDX-License-Identifier: GPL-3.0-only
use super::{TransferFunction, ordered_dither_offsets};
use crate::color::{ColorPrimaries, srgb_to_linear};

#[test]
fn cie_chromaticity_matrices_preserve_d65_white_and_round_trip() {
    let srgb_to_2020 = ColorPrimaries::Srgb.to_primaries(ColorPrimaries::Rec2020);
    let rec2020_to_srgb = ColorPrimaries::Rec2020.to_primaries(ColorPrimaries::Srgb);
    for primaries in [ColorPrimaries::Srgb, ColorPrimaries::DisplayP3] {
        let white = primaries
            .to_primaries(ColorPrimaries::Rec2020)
            .mul_vec([1.0; 3]);
        assert!(
            white.iter().all(|channel| (channel - 1.0).abs() < 1e-12),
            "{white:?}"
        );
    }
    let sample = [0.73, 0.21, 0.48];
    let back = rec2020_to_srgb.mul_vec(srgb_to_2020.mul_vec(sample));
    assert!(sample.iter().zip(back).all(|(a, b)| (a - b).abs() < 1e-12));
}

#[test]
fn dither_offsets_of_the_4_by_4_matrix_have_zero_mean() {
    let total: f64 = ordered_dither_offsets().iter().flatten().sum();
    assert_eq!(total, 0.0);
}

#[test]
fn each_decoded_byte_is_its_transfer_decoding_of_the_byte_over_255() {
    for byte in 0..=u8::MAX {
        let encoded = f64::from(byte) / 255.0;
        assert_eq!(
            TransferFunction::Srgb.decoded_bytes()[usize::from(byte)].to_bits(),
            srgb_to_linear(encoded).to_bits(),
            "sRGB byte {byte}"
        );
        for transfer in TransferFunction::ALL {
            assert_eq!(
                transfer.decoded_bytes()[usize::from(byte)].to_bits(),
                transfer.decode(encoded).to_bits(),
                "{transfer:?} byte {byte}"
            );
        }
    }
}
