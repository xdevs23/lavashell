// SPDX-License-Identifier: GPL-3.0-only
use super::{DitheredSrgbCodes, exact_code};
use crate::host_output_encoder::code_thresholds::CodeThresholds;
use lavashell_draw::ordered_dither_offsets;

const NEIGHBOURS_CHECKED_ON_EACH_SIDE: usize = 256;
const SWEEP_SAMPLES: u32 = 1 << 18;
const GOLDEN_RATIO_STRIDE: u64 = 0x9E37_79B9_7F4A_7C15;

struct Cell<'table> {
    x: u32,
    y: u32,
    offset: f64,
    thresholds: &'table CodeThresholds,
}

fn cells(codes: &DitheredSrgbCodes) -> Vec<Cell<'_>> {
    let offsets = ordered_dither_offsets();
    let rows = (0_u32..).zip(offsets.iter().zip(&codes.rows));
    rows.flat_map(|(y, (offsets, thresholds))| {
        let columns = (0_u32..).zip(offsets.iter().zip(thresholds));
        columns.map(move |(x, (&offset, thresholds))| Cell {
            x,
            y,
            offset,
            thresholds,
        })
    })
    .collect()
}

fn assert_exact_at(codes: &DitheredSrgbCodes, cell: &Cell<'_>, linear: f64) {
    assert_eq!(
        codes.code(linear, cell.x, cell.y),
        exact_code(linear, cell.offset),
        "cell ({}, {}) at {linear:e} ({:#018x})",
        cell.x,
        cell.y,
        linear.to_bits()
    );
}

fn assert_exact_around(codes: &DitheredSrgbCodes, cell: &Cell<'_>, center: f64) {
    let below = std::iter::successors(Some(center), |value| Some(value.next_down()));
    let above = std::iter::successors(Some(center), |value| Some(value.next_up()));
    let window = (below.take(NEIGHBOURS_CHECKED_ON_EACH_SIDE + 1))
        .chain(above.skip(1).take(NEIGHBOURS_CHECKED_ON_EACH_SIDE));
    for linear in window {
        assert_exact_at(codes, cell, linear);
    }
}

#[test]
fn every_dither_cell_has_one_table_with_a_threshold_for_each_code_above_the_lowest()
-> Result<(), f64> {
    let codes = DitheredSrgbCodes::get()?;
    let cells = cells(codes);
    assert_eq!(cells.len(), 16);
    for cell in &cells {
        let lowest = cell.thresholds.lowest;
        assert_eq!(exact_code(f64::NEG_INFINITY, cell.offset), Some(lowest));
        let highest = exact_code(f64::INFINITY, cell.offset).ok_or(f64::INFINITY)?;
        assert_eq!(highest, u8::MAX);
        assert_eq!(
            cell.thresholds.thresholds.len(),
            usize::from(highest - lowest)
        );
    }
    Ok(())
}

#[test]
fn each_threshold_is_the_first_value_at_which_the_exact_code_rises_by_one() -> Result<(), f64> {
    let codes = DitheredSrgbCodes::get()?;
    for cell in cells(codes) {
        let below_codes = cell.thresholds.lowest..u8::MAX;
        for (below, &threshold) in below_codes.zip(&cell.thresholds.thresholds) {
            assert_eq!(exact_code(threshold.next_down(), cell.offset), Some(below));
            assert_eq!(exact_code(threshold, cell.offset), Some(below + 1));
        }
        assert!(
            (cell.thresholds.thresholds.windows(2)).all(|pair| pair[0] < pair[1]),
            "cell ({}, {})",
            cell.x,
            cell.y
        );
    }
    Ok(())
}

#[test]
fn the_table_gives_the_exact_code_for_every_value_near_each_threshold() -> Result<(), f64> {
    let codes = DitheredSrgbCodes::get()?;
    for cell in cells(codes) {
        for &threshold in &cell.thresholds.thresholds {
            assert_exact_around(codes, &cell, threshold);
        }
    }
    Ok(())
}

#[test]
fn the_table_gives_the_exact_code_around_zero_the_srgb_curve_joint_one_and_the_extremes()
-> Result<(), f64> {
    let codes = DitheredSrgbCodes::get()?;
    let centers = [
        f64::NEG_INFINITY,
        f64::MIN,
        -1.0,
        -f64::MIN_POSITIVE,
        -0.0,
        0.0,
        f64::MIN_POSITIVE,
        0.003_130_8,
        1.0,
        f64::MAX,
        f64::INFINITY,
    ];
    for cell in cells(codes) {
        for center in centers {
            assert_exact_around(codes, &cell, center);
        }
    }
    Ok(())
}

#[test]
fn a_nan_has_no_code_in_the_table_or_the_exact_encoding() -> Result<(), f64> {
    let codes = DitheredSrgbCodes::get()?;
    let nans = [
        f64::NAN,
        -f64::NAN,
        f64::from_bits(0x7FF0_0000_0000_0001),
        f64::from_bits(0xFFFF_FFFF_FFFF_FFFF),
    ];
    for cell in cells(codes) {
        for nan in nans {
            assert_eq!(codes.code(nan, cell.x, cell.y), None);
            assert_eq!(exact_code(nan, cell.offset), None);
        }
    }
    Ok(())
}

#[test]
fn the_table_gives_the_exact_code_for_values_spread_over_every_bit_pattern() -> Result<(), f64> {
    let codes = DitheredSrgbCodes::get()?;
    let cells = cells(codes);
    let patterns = std::iter::successors(Some(0_u64), |bits| {
        Some(bits.wrapping_add(GOLDEN_RATIO_STRIDE))
    });
    for (bits, cell) in patterns.zip(cells.iter().cycle()).take(1 << 20) {
        assert_exact_at(codes, cell, f64::from_bits(bits));
    }
    Ok(())
}

#[test]
fn the_table_gives_the_exact_code_for_values_spread_evenly_over_the_unit_interval()
-> Result<(), f64> {
    let codes = DitheredSrgbCodes::get()?;
    for cell in cells(codes) {
        for step in 0..=SWEEP_SAMPLES {
            assert_exact_at(codes, &cell, f64::from(step) / f64::from(SWEEP_SAMPLES));
        }
    }
    Ok(())
}

#[test]
fn a_pixel_takes_the_table_of_its_position_modulo_four_in_each_direction() -> Result<(), f64> {
    let codes = DitheredSrgbCodes::get()?;
    for cell in cells(codes) {
        for step in 0..=255 {
            let linear = f64::from(step) / 255.0;
            let code = codes.code(linear, cell.x, cell.y);
            for (x, y) in [
                (cell.x + 4, cell.y),
                (cell.x, cell.y + 8),
                (cell.x + 4092, cell.y + 4),
            ] {
                assert_eq!(codes.code(linear, x, y), code, "({x}, {y}) at {linear}");
            }
        }
    }
    Ok(())
}
