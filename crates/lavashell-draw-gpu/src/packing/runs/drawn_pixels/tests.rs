// SPDX-License-Identifier: GPL-3.0-only
use super::*;
use crate::packing::drawn_quads::DrawnQuads;
use lavashell_draw::DrawError;
use std::num::TryFromIntError;

#[derive(Debug, thiserror::Error)]
enum GridTestFailure {
    #[error(transparent)]
    Backend(#[from] GpuDrawError),
    #[error(transparent)]
    Draw(#[from] DrawError),
    #[error("a test value is outside the integer range of the type it is converted to")]
    IntegerRange(#[from] TryFromIntError),
}

fn square(left: u32, top: u32, side: u32) -> Result<PixelRect, DrawError> {
    let [left, top, side] = [left, top, side].map(f64::from);
    PixelRect::from_edges(left, top, left + side, top + side)
}

fn squares_in_a_row(count: u32, side: u32, gap: u32) -> Result<Vec<PixelRect>, DrawError> {
    (0..count)
        .map(|at| square(at * (side + gap), at % 7 * side, side))
        .collect()
}

fn cells_at(extent: PixelExtent, side: NonZeroU32) -> u64 {
    u64::from(extent.width().div_ceil(side.get())) * u64::from(extent.height().div_ceil(side.get()))
}

fn pixels_of(rects: &[PixelRect], extent: PixelExtent) -> Result<u64, GridTestFailure> {
    (rects.iter())
        .filter_map(|rect| rect.pixel_range(extent))
        .try_fold(0, |sum, pixels| {
            Ok(sum + u64::try_from(pixels.pixel_count())?)
        })
}

#[test]
fn the_finest_cells_of_a_pass_of_one_pixel_pieces_on_a_large_surface_are_no_more_than_the_pixels_drawn()
-> Result<(), GridTestFailure> {
    let extent = PixelExtent::new(7680, 4320)?;
    let drawn = squares_in_a_row(1000, 1, 6)?;
    let side = finest_cell_side(&drawn, extent)?;
    assert!(side.is_power_of_two(), "{side} is no power of two");
    assert!(cells_at(extent, side) <= pixels_of(&drawn, extent)?);
    Ok(())
}

#[test]
fn passes_of_pieces_of_similar_sides_take_one_finest_cell_side() -> Result<(), GridTestFailure> {
    let extent = PixelExtent::new(1920, 1080)?;
    let smaller = finest_cell_side(&squares_in_a_row(120, 9, 4)?, extent)?;
    let larger = finest_cell_side(&squares_in_a_row(120, 13, 2)?, extent)?;
    assert_eq!(smaller, larger);
    assert!(
        smaller.get() >= 13,
        "cells of side {smaller} are smaller than the pieces"
    );
    Ok(())
}

#[test]
fn the_finest_cells_of_a_pass_without_a_pixel_drawn_cover_the_surface_in_one_cell()
-> Result<(), GridTestFailure> {
    let extent = PixelExtent::new(300, 200)?;
    let side = finest_cell_side(&[square(400, 0, 10)?], extent)?;
    assert_eq!(cells_at(extent, side), 1);
    Ok(())
}

fn cell_side(side: u32) -> Result<NonZeroU32, TryFromIntError> {
    NonZeroU32::try_from(side)
}

#[test]
fn a_grid_built_for_a_smaller_surface_finds_the_run_over_pixels_beyond_it()
-> Result<(), GridTestFailure> {
    let mut drawn = DrawnPixels::default();
    drawn.add(square(0, 0, 10)?, 0);
    let small = PixelExtent::new(64, 64)?;
    assert_eq!(
        drawn.last_run_over(square(5, 5, 10)?, small, cell_side(16)?)?,
        Some(0)
    );
    drawn.clear()?;
    drawn.add(square(3000, 20, 10)?, 1);
    let wide = PixelExtent::new(4000, 40)?;
    assert_eq!(
        drawn.last_run_over(square(3005, 25, 10)?, wide, cell_side(16)?)?,
        Some(1)
    );
    assert_eq!(
        drawn.last_run_over(square(5, 5, 10)?, wide, cell_side(16)?)?,
        None
    );
    Ok(())
}

#[test]
fn a_grid_rebuilt_for_coarser_cells_finds_the_run_over_a_pixel() -> Result<(), GridTestFailure> {
    let extent = PixelExtent::new(512, 512)?;
    let mut drawn = DrawnPixels::default();
    drawn.add(square(100, 100, 2)?, 0);
    assert_eq!(
        drawn.last_run_over(square(101, 101, 2)?, extent, cell_side(2)?)?,
        Some(0)
    );
    drawn.clear()?;
    drawn.add(square(200, 200, 60)?, 1);
    drawn.add(square(300, 300, 2)?, 2);
    assert_eq!(
        drawn.last_run_over(square(250, 250, 2)?, extent, cell_side(64)?)?,
        Some(1)
    );
    assert_eq!(
        drawn.last_run_over(square(100, 100, 2)?, extent, cell_side(64)?)?,
        None
    );
    Ok(())
}

#[test]
fn a_cleared_grid_finds_no_run_over_pixels_drawn_before_it_was_cleared()
-> Result<(), GridTestFailure> {
    let extent = PixelExtent::new(1024, 64)?;
    let mut drawn = DrawnPixels::default();
    let pieces = squares_in_a_row(100, 2, 8)?;
    for (run, &piece) in pieces.iter().enumerate() {
        drawn.add(piece, run);
    }
    let across_the_row = PixelRect::from_edges(0.0, 0.0, 1024.0, 64.0)?;
    assert_eq!(
        drawn.last_run_over(across_the_row, extent, cell_side(2)?)?,
        Some(99)
    );
    drawn.clear()?;
    drawn.add(square(500, 30, 2)?, 0);
    assert_eq!(
        drawn.last_run_over(across_the_row, extent, cell_side(2)?)?,
        Some(0)
    );
    drawn.clear()?;
    assert_eq!(
        drawn.last_run_over(across_the_row, extent, cell_side(2)?)?,
        None
    );
    Ok(())
}

#[test]
fn drawn_quads_rejects_hollow_middle_overlap_and_detects_strip_overlap()
-> Result<(), GridTestFailure> {
    let extent = PixelExtent::new(256, 256)?;
    let ring = DrawnQuads::from_slice(&[
        PixelRect::from_edges(10.0, 10.0, 110.0, 20.0)?,
        PixelRect::from_edges(10.0, 100.0, 110.0, 110.0)?,
        PixelRect::from_edges(10.0, 20.0, 20.0, 100.0)?,
        PixelRect::from_edges(100.0, 20.0, 110.0, 100.0)?,
    ]);
    let mut drawn = DrawnPixels::default();
    for &strip in ring.as_slice() {
        drawn.add(strip, 0);
    }
    let middle = PixelRect::from_edges(30.0, 30.0, 90.0, 90.0)?;
    let edge = PixelRect::from_edges(15.0, 30.0, 50.0, 90.0)?;
    let outside = PixelRect::from_edges(120.0, 10.0, 140.0, 40.0)?;
    assert_eq!(drawn.last_run_over(middle, extent, cell_side(16)?)?, None);
    assert_eq!(drawn.last_run_over(edge, extent, cell_side(16)?)?, Some(0));
    assert_eq!(drawn.last_run_over(outside, extent, cell_side(16)?)?, None);
    Ok(())
}
