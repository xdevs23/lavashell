// SPDX-License-Identifier: GPL-3.0-only
use super::{CHANNEL_MAX, Gamut, GamutPrimaries};

mod oklab;
mod space;
mod transfer;

type Matrix = [[f64; 3]; 3];

const SMALLEST_F64_STEPPING_BY_ONE: f64 = 4_503_599_627_370_496.0;

pub(super) fn decode(channel: f64, gamut: Gamut) -> f64 {
    let transfer = gamut.space().transfer;
    transfer.to_linear(channel.abs()).copysign(channel)
}

pub(super) fn encode(channel: f64, gamut: Gamut) -> f64 {
    let transfer = gamut.space().transfer;
    transfer.to_encoded(channel.abs()).copysign(channel)
}

pub(super) fn convert(channels: [f64; 3], from: Gamut, to: Gamut) -> [f64; 3] {
    if from == to {
        return channels;
    }
    let xyz = multiply(&from.space().rgb_to_xyz, channels);
    multiply(&to.space().xyz_to_rgb, xyz)
}

pub(super) fn rgb_to_lab(channels: [f64; 3]) -> [f64; 3] {
    oklab::from_linear_srgb(channels)
}

pub(super) fn lab_to_rgb(lab: [f64; 3]) -> [f64; 3] {
    oklab::to_linear_srgb(lab)
}

pub(super) fn primaries(gamut: Gamut) -> GamutPrimaries {
    gamut.space().gamut_primaries()
}

pub(super) fn pack_argb8(encoded: [f64; 3], alpha: f64) -> u32 {
    let [red, green, blue] = encoded.map(channel_byte);
    u32::from_be_bytes([channel_byte(alpha), red, green, blue])
}

fn channel_byte(unit: f64) -> u8 {
    let aligned = (unit * CHANNEL_MAX).min(CHANNEL_MAX) + SMALLEST_F64_STEPPING_BY_ONE;
    let [low, ..] = (aligned.to_bits())
        .saturating_sub(SMALLEST_F64_STEPPING_BY_ONE.to_bits())
        .to_le_bytes();
    low
}

fn multiply(matrix: &Matrix, [x, y, z]: [f64; 3]) -> [f64; 3] {
    matrix.map(|[first, second, third]| first * x + second * y + third * z)
}

#[cfg(test)]
mod tests;
