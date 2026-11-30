// SPDX-License-Identifier: GPL-3.0-only
use super::*;

fn build_polygon(corners: &[[f64; 2]]) -> Result<Vec<FlatSegment>, DrawError> {
    (corners.iter().zip(corners.iter().cycle().skip(1)))
        .map(|(start, end)| FlatSegment::new(*start, *end))
        .collect()
}

fn build_star() -> Result<(Vec<FlatSegment>, PixelRect), DrawError> {
    let segments = build_polygon(&[
        [50.25, 3.5],
        [61.0, 40.125],
        [97.5, 41.0],
        [68.75, 62.5],
        [79.0, 98.25],
        [50.0, 76.0],
        [20.5, 97.75],
        [31.25, 62.0],
        [2.0, 40.5],
        [38.5, 39.75],
    ])?;
    Ok((segments, PixelRect::from_edges(2.0, 3.5, 97.5, 98.25)?))
}

fn count_winding_at(segments: &[FlatSegment], [x, y]: [f64; 2]) -> i32 {
    (segments.iter())
        .map(|segment| {
            let ([x0, y0], [x1, y1]) = (segment.start(), segment.end());
            let spans = (y0 <= y && y < y1) || (y1 <= y && y < y0);
            let crossing = x0 + (y - y0) * (x1 - x0) / (y1 - y0);
            match (spans && crossing < x, y0 < y1) {
                (false, _) => 0,
                (true, true) => 1,
                (true, false) => -1,
            }
        })
        .sum()
}

fn find_tile_of_center(tiles: &PathTiles, bounds: PixelRect, [x, y]: [f64; 2]) -> &[FlatSegment] {
    let count_tiles_starting_before = |low: f64, center: f64, count: usize| {
        std::iter::successors(Some(low + PATH_TILE_PIXELS), |start| {
            Some(start + PATH_TILE_PIXELS)
        })
        .take(count - 1)
        .filter(|&start| start <= center)
        .count()
    };
    let column = count_tiles_starting_before(bounds.min_x(), x + 0.5, tiles.columns);
    let row = count_tiles_starting_before(bounds.min_y(), y + 0.5, tiles.rows);
    &tiles.tiles[row * tiles.columns + column]
}

fn list_pixel_corners() -> impl Iterator<Item = [f64; 2]> {
    (-8..424).step_by(3).flat_map(|row| {
        (-8..424)
            .step_by(5)
            .map(move |column| [f64::from(column) / 4.0, f64::from(row) / 4.0])
    })
}

#[test]
fn every_point_of_a_pixel_has_the_winding_of_the_whole_path_in_the_tile_of_its_center()
-> Result<(), DrawError> {
    let (segments, bounds) = build_star()?;
    let tiles = bin_segments_into_tiles(&segments, bounds)?;
    for corner in list_pixel_corners() {
        let tile = find_tile_of_center(&tiles, bounds, corner);
        for [dx, dy] in [[0.03125, 0.0625], [0.5, 0.5], [0.96875, 0.90625]] {
            let point = [corner[0] + dx, corner[1] + dy];
            assert_eq!(
                count_winding_at(tile, point),
                count_winding_at(&segments, point),
                "{point:?}"
            );
        }
    }
    Ok(())
}

#[test]
fn every_segment_that_reaches_a_pixel_is_in_the_tile_of_its_center() -> Result<(), DrawError> {
    let (segments, bounds) = build_star()?;
    let tiles = bin_segments_into_tiles(&segments, bounds)?;
    for corner in list_pixel_corners() {
        let tile = find_tile_of_center(&tiles, bounds, corner);
        let overlaps_pixel = |low_of_pixel: f64, (low, high): (f64, f64)| {
            low <= low_of_pixel + 1.0 && high >= low_of_pixel
        };
        for segment in &segments {
            let reaches = overlaps_pixel(corner[1], find_rows_spanned(*segment))
                && overlaps_pixel(corner[0], find_columns_spanned(*segment));
            assert!(
                !reaches || tile.contains(segment),
                "{corner:?}: {segment:?}"
            );
        }
    }
    Ok(())
}

#[test]
fn a_tile_no_segment_reaches_holds_only_vertical_segments_beside_it() -> Result<(), DrawError> {
    let (segments, bounds) = build_star()?;
    let tiles = bin_segments_into_tiles(&segments, bounds)?;
    let inside = find_tile_of_center(&tiles, bounds, [48.0, 60.0]);
    assert_ne!(inside.len(), 0);
    for segment in inside {
        assert_eq!(segment.start()[0], segment.end()[0], "{segment:?}");
        assert!(!segments.contains(segment), "{segment:?}");
    }
    Ok(())
}

#[test]
fn a_path_without_height_has_one_row_of_tiles() -> Result<(), DrawError> {
    let segments = vec![FlatSegment::new([1.0, 5.0], [40.0, 5.0])?];
    let tiles = bin_segments_into_tiles(&segments, PixelRect::from_edges(1.0, 5.0, 40.0, 5.0)?)?;
    assert_eq!((tiles.columns, tiles.rows, tiles.tiles.len()), (3, 1, 3));
    Ok(())
}
