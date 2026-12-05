// SPDX-License-Identifier: GPL-3.0-only
use super::space::{D65_WHITE, chromaticity};
use super::{
    Matrix, convert, decode, encode, lab_to_rgb, multiply, pack_argb8, primaries, rgb_to_lab,
};
use crate::color::{Chromaticity, Color, Gamut};
use vectors::{
    CONVERSIONS, D65_CHROMATICITY, LINEAR_SRGB_FROM_OKLAB, OKLAB_FROM_LINEAR_SRGB, REC2020_DECODED,
    REC2020_ENCODED, SAMPLES, SRGB_DECODED, SRGB_ENCODED,
};

mod vectors;

#[track_caller]
fn assert_same_bits(actual: &[f64], expected: &[f64]) {
    assert_eq!(
        actual
            .iter()
            .map(|value| value.to_bits())
            .collect::<Vec<_>>(),
        expected
            .iter()
            .map(|value| value.to_bits())
            .collect::<Vec<_>>(),
        "{actual:?} differs from {expected:?}"
    );
}

fn curve(gamut: Gamut) -> (&'static [f64], &'static [f64]) {
    match gamut {
        Gamut::Srgb | Gamut::DisplayP3 => (&SRGB_DECODED, &SRGB_ENCODED),
        Gamut::Rec2020 => (&REC2020_DECODED, &REC2020_ENCODED),
    }
}

#[test]
fn each_transfer_curve_keeps_the_sign_and_gives_the_reference_values_to_the_bit() {
    for gamut in Gamut::ALL {
        let (decoded, encoded) = curve(gamut);
        assert_same_bits(&SAMPLES.map(|sample| decode(sample, gamut)), decoded);
        assert_same_bits(&SAMPLES.map(|sample| encode(sample, gamut)), encoded);
    }
}

#[test]
fn linear_light_converts_between_gamuts_to_the_reference_values_to_the_bit() {
    for (from, to, channels, expected) in CONVERSIONS {
        assert_same_bits(&convert(channels, from, to), &expected);
    }
    for gamut in Gamut::ALL {
        let channels = [-0.2, 1.3, 0.4];
        assert_same_bits(&convert(channels, gamut, gamut), &channels);
    }
}

#[test]
fn oklab_converts_both_ways_to_the_reference_values_to_the_bit() {
    for (linear, lab) in OKLAB_FROM_LINEAR_SRGB {
        assert_same_bits(&rgb_to_lab(linear), &lab);
    }
    for (lab, linear) in LINEAR_SRGB_FROM_OKLAB {
        assert_same_bits(&lab_to_rgb(lab), &linear);
    }
}

#[test]
fn each_gamut_has_its_published_primaries_and_the_d65_white() {
    let published = [
        (Gamut::Srgb, [(0.64, 0.33), (0.30, 0.60), (0.15, 0.06)]),
        (
            Gamut::DisplayP3,
            [(0.680, 0.320), (0.265, 0.690), (0.150, 0.060)],
        ),
        (
            Gamut::Rec2020,
            [(0.708, 0.292), (0.170, 0.797), (0.131, 0.046)],
        ),
    ];
    for (gamut, [red, green, blue]) in published {
        let primaries = primaries(gamut);
        let chromaticities = [
            primaries.red,
            primaries.green,
            primaries.blue,
            primaries.white,
        ];
        let expected = [red, green, blue].map(|(x, y)| Chromaticity { x, y });
        assert_eq!(chromaticities[..3], expected);
        assert_same_bits(
            &[primaries.white.x, primaries.white.y],
            &[D65_CHROMATICITY.x, D65_CHROMATICITY.y],
        );
    }
}

fn rgb_to_xyz_of(gamut: Gamut) -> Matrix {
    let primaries = primaries(gamut);
    let columns = [primaries.red, primaries.green, primaries.blue]
        .map(|Chromaticity { x, y }| [x / y, 1.0, (1.0 - x - y) / y]);
    let unscaled: Matrix = [0, 1, 2].map(|row| columns.map(|column| column[row]));
    let scales = multiply(&inverse(&unscaled), D65_WHITE);
    unscaled.map(|row| [0, 1, 2].map(|column| row[column] * scales[column]))
}

fn cross([ax, ay, az]: [f64; 3], [bx, by, bz]: [f64; 3]) -> [f64; 3] {
    [ay * bz - az * by, az * bx - ax * bz, ax * by - ay * bx]
}

fn inverse(matrix: &Matrix) -> Matrix {
    let [top, middle, bottom] = *matrix;
    let columns = [
        cross(middle, bottom),
        cross(bottom, top),
        cross(top, middle),
    ];
    let [first, ..] = columns;
    let determinant: f64 = top
        .iter()
        .zip(first)
        .map(|(entry, cofactor)| entry * cofactor)
        .sum();
    [0, 1, 2].map(|row| columns.map(|column| column[row] / determinant))
}

#[test]
fn each_matrix_is_its_published_primaries_and_white_rounded_to_seven_decimals() {
    let rounding = 0.5e-7 + 4.0 * f64::EPSILON;
    for gamut in Gamut::ALL {
        let space = gamut.space();
        let computed = rgb_to_xyz_of(gamut);
        let inverted = inverse(&computed);
        for (matrix, expected) in [(space.rgb_to_xyz, computed), (space.xyz_to_rgb, inverted)] {
            for (row, expected_row) in matrix.iter().zip(expected) {
                for (entry, expected_entry) in row.iter().zip(expected_row) {
                    assert!(
                        (entry - expected_entry).abs() <= rounding,
                        "{gamut:?}: {entry} differs from {expected_entry}"
                    );
                }
            }
        }
        assert_eq!(chromaticity(D65_WHITE), primaries(gamut).white);
    }
}

#[test]
fn colors_pack_into_argb_bytes_to_the_reference_values() {
    let packed = [
        (Color::rgb(0x0012_3456), 0xff12_3456),
        (Color::oklch(0.7, 0.35, 145.0), 0xff00_bf34),
        (
            Color::encoded([0.2, 0.5, 0.9], 1.0, Gamut::DisplayP3),
            0xff00_82e9,
        ),
        (Color::oklab(0.5, 0.1, -0.1).with_alpha(0.5), 0x8081_459a),
        (Color::TRANSPARENT, 0x0000_0000),
        (
            Color::linear([1.0, 0.5, 0.0], 0.25, Gamut::Rec2020),
            0x40ff_c378,
        ),
        (
            Color::encoded([1.2, -0.1, 0.5], 0.3, Gamut::Rec2020),
            0x4cff_92ab,
        ),
    ];
    for (color, argb) in packed {
        assert_eq!(color.to_argb8(), argb, "{color:?}");
    }
}

#[test]
fn a_channel_byte_rounds_half_to_even_and_saturates() {
    let byte = |unit: f64| pack_argb8([0.0; 3], unit).to_be_bytes()[0];
    assert_eq!(byte(127.5 / 255.0), 128);
    assert_eq!(byte(126.5 / 255.0), 126);
    assert_eq!(byte(0.5 / 255.0), 0);
    assert_eq!(byte(1.5 / 255.0), 2);
    assert_eq!(byte(-0.25), 0);
    assert_eq!(byte(f64::NEG_INFINITY), 0);
    assert_eq!(byte(1.25), 255);
    assert_eq!(byte(f64::INFINITY), 255);
    assert_eq!(byte(f64::NAN), 255);
    assert_eq!(
        pack_argb8([1.0, 0.5, 0.25], 0.75),
        u32::from_be_bytes([191, 255, 128, 64])
    );
}
