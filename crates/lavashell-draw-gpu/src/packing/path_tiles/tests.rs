// SPDX-License-Identifier: GPL-3.0-only
use super::*;
use lavashell_draw::DrawError;

fn build_polygon(corners: &[[f64; 2]]) -> Result<Vec<FlatSegment>, DrawError> {
    (corners.iter().zip(corners.iter().cycle().skip(1)))
        .map(|(start, end)| FlatSegment::new(*start, *end))
        .collect()
}

fn build_star() -> Result<(Vec<FlatSegment>, PixelRect), GpuDrawError> {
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

fn count_winding_in_tile_at(tile: &PathTile, point: [f64; 2]) -> i32 {
    match tile {
        PathTile::Winding(winding) => *winding,
        PathTile::Edges { winding, segments } => winding + count_winding_at(segments, point),
    }
}

fn find_tile_of_center(tiles: &PathTiles, [x, y]: [f64; 2]) -> &PathTile {
    let side = f64::from(tiles.tile_pixels);
    let count_tiles_starting_before = |low: f64, center: f64, count: usize| {
        (1_u32..)
            .take(count - 1)
            .map(|index| low + f64::from(index) * side)
            .filter(|&start| start <= center)
            .count()
    };
    let column = count_tiles_starting_before(tiles.bounds.min_x(), x + 0.5, tiles.columns);
    let row = count_tiles_starting_before(tiles.bounds.min_y(), y + 0.5, tiles.rows);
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
-> Result<(), GpuDrawError> {
    let (segments, bounds) = build_star()?;
    let tiles = bin_segments_into_tiles(&segments, bounds)?;
    for corner in list_pixel_corners() {
        let tile = find_tile_of_center(&tiles, corner);
        for [dx, dy] in [[0.03125, 0.0625], [0.5, 0.5], [0.96875, 0.90625]] {
            let point = [corner[0] + dx, corner[1] + dy];
            assert_eq!(
                count_winding_in_tile_at(tile, point),
                count_winding_at(&segments, point),
                "{point:?}"
            );
        }
    }
    Ok(())
}

#[test]
fn every_segment_that_reaches_a_pixel_is_in_the_tile_of_its_center() -> Result<(), GpuDrawError> {
    let (segments, bounds) = build_star()?;
    let tiles = bin_segments_into_tiles(&segments, bounds)?;
    for corner in list_pixel_corners() {
        let tile = find_tile_of_center(&tiles, corner);
        let overlaps_pixel = |low_of_pixel: f64, (low, high): (f64, f64)| {
            low <= low_of_pixel + 1.0 && high >= low_of_pixel
        };
        for segment in &segments {
            let reaches = overlaps_pixel(corner[1], find_rows_spanned(*segment))
                && overlaps_pixel(corner[0], find_columns_spanned(*segment));
            let kept =
                matches!(tile, PathTile::Edges { segments: kept, .. } if kept.contains(segment));
            assert!(!reaches || kept, "{corner:?}: {segment:?}");
        }
    }
    Ok(())
}

#[test]
fn a_tile_no_segment_reaches_has_the_winding_of_the_path_around_it() -> Result<(), GpuDrawError> {
    let (segments, bounds) = build_star()?;
    let tiles = bin_segments_into_tiles(&segments, bounds)?;
    assert_eq!(
        find_tile_of_center(&tiles, [48.0, 60.0]),
        &PathTile::Winding(-1)
    );
    assert_eq!(
        find_tile_of_center(&tiles, [-4.0, -4.0]),
        &PathTile::Winding(0)
    );
    Ok(())
}

#[test]
fn a_tile_inside_two_contours_has_the_sum_of_their_windings() -> Result<(), GpuDrawError> {
    let square =
        |low: f64, high: f64| build_polygon(&[[low, low], [high, low], [high, high], [low, high]]);
    let reversed =
        |low: f64, high: f64| build_polygon(&[[low, low], [low, high], [high, high], [high, low]]);
    let bounds = PixelRect::from_edges(0.25, 0.25, 139.75, 139.75)?;
    for (inner, winding) in [(square(40.5, 100.5)?, -2), (reversed(40.5, 100.5)?, 0)] {
        let segments = [square(0.25, 139.75)?, inner].concat();
        let tiles = bin_segments_into_tiles(&segments, bounds)?;
        assert_eq!(
            find_tile_of_center(&tiles, [70.0, 70.0]),
            &PathTile::Winding(winding)
        );
        assert_eq!(
            find_tile_of_center(&tiles, [22.0, 70.0]),
            &PathTile::Winding(-1)
        );
    }
    Ok(())
}

#[test]
fn a_tile_beside_a_winding_step_inside_its_rows_keeps_the_step_as_vertical_segments()
-> Result<(), GpuDrawError> {
    let segments = vec![FlatSegment::new([2.0, 1.0], [2.0, 24.5])?];
    let bounds = PixelRect::from_edges(1.0, 1.0, 64.0, 48.0)?;
    let tiles = bin_segments_into_tiles(&segments, bounds)?;
    let tile = find_tile_of_center(&tiles, [40.0, 20.0]);
    let kept = match tile {
        PathTile::Edges { segments, .. } => segments.as_slice(),
        PathTile::Winding(_) => &[],
    };
    assert_ne!(kept.len(), 0, "{tile:?}");
    for segment in kept {
        assert_eq!(segment.start()[0], segment.end()[0], "{segment:?}");
        assert!(!segments.contains(segment), "{segment:?}");
    }
    for point in [[40.5, 20.5], [40.5, 30.5]] {
        assert_eq!(
            count_winding_in_tile_at(tile, point),
            count_winding_at(&segments, point),
            "{point:?}"
        );
    }
    Ok(())
}

fn build_left_edge_joined_inside_the_rows_of_a_tile() -> Result<Vec<FlatSegment>, GpuDrawError> {
    Ok(vec![
        FlatSegment::new([2.0, 1.0], [2.0, 24.5])?,
        FlatSegment::new([2.0, 24.5], [2.0, 48.0])?,
    ])
}

#[test]
fn a_tile_beside_edges_whose_steps_cancel_where_they_join_has_their_winding()
-> Result<(), GpuDrawError> {
    let joined = build_left_edge_joined_inside_the_rows_of_a_tile()?;
    let bounds = PixelRect::from_edges(1.0, 1.0, 64.0, 48.0)?;
    let tiles = bin_segments_into_tiles(&joined, bounds)?;
    assert_eq!(
        find_tile_of_center(&tiles, [40.0, 24.0]),
        &PathTile::Winding(count_winding_at(&joined, [40.5, 24.5]))
    );
    Ok(())
}

#[test]
fn a_tile_with_edges_beside_a_constant_winding_holds_the_winding_and_only_its_own_edges()
-> Result<(), GpuDrawError> {
    let joined = build_left_edge_joined_inside_the_rows_of_a_tile()?;
    let own = FlatSegment::new([40.0, 20.0], [44.0, 28.0])?;
    let segments = [joined.as_slice(), &[own]].concat();
    let bounds = PixelRect::from_edges(1.0, 1.0, 64.0, 48.0)?;
    let tiles = bin_segments_into_tiles(&segments, bounds)?;
    assert_eq!(
        find_tile_of_center(&tiles, [40.0, 24.0]),
        &PathTile::Edges {
            winding: count_winding_at(&joined, [40.5, 24.5]),
            segments: vec![own],
        }
    );
    Ok(())
}

#[test]
fn a_tile_holds_only_path_segments_and_vertical_segments_on_its_left_edge()
-> Result<(), GpuDrawError> {
    let (segments, bounds) = build_star()?;
    let tiles = bin_segments_into_tiles(&segments, bounds)?;
    let side = f64::from(tiles.tile_pixels);
    let margin = f64::from(GATHER_MARGIN_PIXELS);
    let lefts = (0_u32..)
        .take(tiles.columns)
        .map(|index| bounds.min_x() + f64::from(index) * side - margin);
    for (tile, left) in tiles.tiles.iter().zip(lefts.cycle()) {
        let PathTile::Edges { segments: kept, .. } = tile else {
            continue;
        };
        for segment in kept.iter().filter(|segment| !segments.contains(segment)) {
            assert_eq!(
                [segment.start()[0], segment.end()[0]],
                [left, left],
                "{segment:?}"
            );
        }
    }
    Ok(())
}

#[test]
fn a_path_without_height_has_one_row_of_tiles() -> Result<(), GpuDrawError> {
    let segments = vec![FlatSegment::new([1.0, 5.0], [40.0, 5.0])?];
    let tiles = bin_segments_into_tiles(&segments, PixelRect::from_edges(1.0, 5.0, 40.0, 5.0)?)?;
    assert_eq!(tiles.tile_pixels, 8);
    assert_eq!((tiles.columns, tiles.rows, tiles.tiles.len()), (5, 1, 5));
    Ok(())
}

fn build_regular_polygon(
    center: [f64; 2],
    radius: f64,
    sides: u32,
) -> Result<Vec<FlatSegment>, DrawError> {
    let tau = std::f64::consts::TAU;
    let corners = (0..sides)
        .map(|step| {
            let angle = tau * f64::from(step) / f64::from(sides);
            [
                center[0] + radius * angle.cos(),
                center[1] + radius * angle.sin(),
            ]
        })
        .collect::<Vec<_>>();
    build_polygon(&corners)
}

fn assert_winding_matches_whole_path(
    tiles: &PathTiles,
    segments: &[FlatSegment],
    probes: &[[f64; 2]],
) {
    for &point in probes {
        let tile = find_tile_of_center(tiles, [point[0].floor(), point[1].floor()]);
        assert_eq!(
            count_winding_in_tile_at(tile, point),
            count_winding_at(segments, point),
            "{point:?}"
        );
    }
}

#[test]
fn dense_and_sparse_paths_keep_exact_winding_across_tile_sizes() -> Result<(), GpuDrawError> {
    let dense_icon = build_regular_polygon([12.0, 12.0], 11.5, 400)?;
    let dense_icon_tiles =
        bin_segments_into_tiles(&dense_icon, PixelRect::from_edges(0.0, 0.0, 24.0, 24.0)?)?;
    assert_eq!(dense_icon_tiles.tile_pixels, MIN_PATH_TILE_PIXELS);
    assert_winding_matches_whole_path(
        &dense_icon_tiles,
        &dense_icon,
        &[
            [12.25, 12.25],
            [0.75, 12.5],
            [23.25, 12.5],
            [12.5, 0.75],
            [0.25, 0.25],
        ],
    );

    let scaled_icon = build_regular_polygon([42.0, 42.0], 41.0, 240)?;
    let scaled_icon_tiles =
        bin_segments_into_tiles(&scaled_icon, PixelRect::from_edges(0.0, 0.0, 84.0, 84.0)?)?;
    assert_eq!(scaled_icon_tiles.tile_pixels, 4);
    assert_winding_matches_whole_path(
        &scaled_icon_tiles,
        &scaled_icon,
        &[
            [42.5, 42.5],
            [1.5, 42.5],
            [82.5, 42.5],
            [2.0, 2.0],
            [68.25, 68.75],
        ],
    );

    let medium_dense = build_regular_polygon([128.0, 128.0], 120.0, 1000)?;
    let medium_dense_tiles = bin_segments_into_tiles(
        &medium_dense,
        PixelRect::from_edges(0.0, 0.0, 256.0, 256.0)?,
    )?;
    assert_eq!(medium_dense_tiles.tile_pixels, 8);
    assert_winding_matches_whole_path(
        &medium_dense_tiles,
        &medium_dense,
        &[[128.5, 128.5], [10.5, 128.5], [240.5, 128.5], [4.5, 4.5]],
    );

    let sparse_large =
        build_polygon(&[[0.0, 0.0], [1440.0, 0.0], [1440.0, 3120.0], [0.0, 3120.0]])?;
    let sparse_large_tiles = bin_segments_into_tiles(
        &sparse_large,
        PixelRect::from_edges(0.0, 0.0, 1440.0, 3120.0)?,
    )?;
    assert_eq!(sparse_large_tiles.tile_pixels, TILE_PIXELS);
    assert_winding_matches_whole_path(
        &sparse_large_tiles,
        &sparse_large,
        &[[720.5, 1560.5], [10.5, 10.5], [1439.5, 3119.5]],
    );
    Ok(())
}
