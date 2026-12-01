// SPDX-License-Identifier: GPL-3.0-only
use super::*;

fn granularity(width: u32, height: u32) -> Result<RenderAreaGranularity, PassError> {
    RenderAreaGranularity::of(vk::Extent2D { width, height })
}

fn area(x: i32, y: i32, width: u32, height: u32) -> vk::Rect2D {
    vk::Rect2D {
        offset: vk::Offset2D { x, y },
        extent: vk::Extent2D { width, height },
    }
}

const PROJECTED: vk::Extent2D = vk::Extent2D {
    width: 1280,
    height: 720,
};

#[test]
fn a_granularity_of_one_pixel_keeps_the_area() -> Result<(), PassError> {
    let odd = area(13, 17, 113, 79);
    assert_eq!(granularity(1, 1)?.aligned(odd, PROJECTED)?, odd);
    Ok(())
}

#[test]
fn an_area_at_odd_offsets_grows_outward_to_the_tiles_it_touches() -> Result<(), PassError> {
    let odd = area(13, 17, 113, 79);
    assert_eq!(
        granularity(16, 16)?.aligned(odd, PROJECTED)?,
        area(0, 16, 128, 80)
    );
    assert_eq!(
        granularity(32, 8)?.aligned(odd, PROJECTED)?,
        area(0, 16, 128, 80)
    );
    Ok(())
}

#[test]
fn an_area_at_the_edge_grows_only_to_the_edge_of_the_framebuffer() -> Result<(), PassError> {
    let extent = vk::Extent2D {
        width: 1000,
        height: 700,
    };
    assert_eq!(
        granularity(32, 32)?.aligned(area(990, 690, 7, 7), extent)?,
        area(960, 672, 40, 28)
    );
    Ok(())
}

#[test]
fn every_aligned_area_covers_the_area_and_meets_the_granularity_rule() -> Result<(), PassError> {
    let extent = vk::Extent2D {
        width: 19,
        height: 11,
    };
    for (step_x, step_y) in [(1, 1), (3, 4), (16, 16), (5, 32)] {
        let grid = granularity(step_x, step_y)?;
        for (x, width) in spans(extent.width) {
            for (y, height) in spans(extent.height) {
                let requested = area(x, y, width, height);
                let aligned = grid.aligned(requested, extent)?;
                for (start, length, step, room, inner_start, inner_length) in [
                    (
                        aligned.offset.x,
                        aligned.extent.width,
                        step_x,
                        extent.width,
                        x,
                        width,
                    ),
                    (
                        aligned.offset.y,
                        aligned.extent.height,
                        step_y,
                        extent.height,
                        y,
                        height,
                    ),
                ] {
                    let (start, inner_start) = (i64::from(start), i64::from(inner_start));
                    let end = start + i64::from(length);
                    let (step, room) = (i64::from(step), i64::from(room));
                    assert!(start <= inner_start && inner_start + i64::from(inner_length) <= end);
                    assert!(start % step == 0, "{aligned:?} for {requested:?}");
                    assert!(end % step == 0 || end == room, "{aligned:?}");
                    assert!(end <= room);
                    assert!(start + step > inner_start, "{aligned:?} grows past a tile");
                }
            }
        }
    }
    Ok(())
}

fn spans(room: u32) -> impl Iterator<Item = (i32, u32)> {
    (0..room).flat_map(move |start| {
        (1..=room - start).filter_map(move |length| Some((i32::try_from(start).ok()?, length)))
    })
}

#[test]
fn an_area_reaching_outside_the_framebuffer_is_refused() -> Result<(), PassError> {
    let grid = granularity(16, 16)?;
    for outside in [area(-1, 0, 8, 8), area(1275, 0, 8, 8), area(0, 715, 8, 8)] {
        assert!(matches!(
            grid.aligned(outside, PROJECTED),
            Err(PassError::RenderArea(refused)) if refused == outside
        ));
    }
    Ok(())
}

#[test]
fn a_reported_granularity_with_a_side_of_zero_is_refused() {
    for (width, height) in [(0, 16), (16, 0), (0, 0)] {
        assert!(matches!(
            granularity(width, height),
            Err(PassError::RenderAreaGranularity(reported))
                if reported == vk::Extent2D { width, height }
        ));
    }
}

fn refuses_every_area(grid: RenderAreaGranularity, areas: &[vk::Rect2D]) {
    for empty in areas {
        assert!(matches!(
            grid.aligned(*empty, PROJECTED),
            Err(PassError::RenderArea(refused)) if refused == *empty
        ));
    }
}

#[test]
fn an_area_of_zero_width_is_refused_on_and_off_the_grid() -> Result<(), PassError> {
    for (width, height) in [(1, 1), (16, 16), (32, 16)] {
        refuses_every_area(
            granularity(width, height)?,
            &[
                area(0, 0, 0, 16),
                area(32, 16, 0, 32),
                area(13, 17, 0, 79),
                area(13, 17, 0, 0),
            ],
        );
    }
    Ok(())
}

#[test]
fn an_area_of_zero_height_is_refused_on_and_off_the_grid() -> Result<(), PassError> {
    for (width, height) in [(1, 1), (16, 16), (32, 16)] {
        refuses_every_area(
            granularity(width, height)?,
            &[
                area(0, 0, 16, 0),
                area(32, 16, 32, 0),
                area(13, 17, 113, 0),
                area(1279, 719, 1, 0),
            ],
        );
    }
    Ok(())
}

#[test]
fn a_forced_granularity_is_combined_with_the_reported_one_into_their_least_common_multiple()
-> Result<(), PassError> {
    let forced = granularity(32, 16)?;
    for (reported, combined) in [
        ((1, 1), (32, 16)),
        ((32, 16), (32, 16)),
        ((64, 64), (64, 64)),
        ((24, 12), (96, 48)),
        ((7, 5), (224, 80)),
    ] {
        assert_eq!(
            granularity(reported.0, reported.1)?.common_multiple(forced)?,
            granularity(combined.0, combined.1)?
        );
    }
    Ok(())
}

#[test]
fn a_forced_granularity_without_a_common_multiple_within_32_bits_is_refused()
-> Result<(), PassError> {
    let reported = granularity(65_537, 1)?;
    let forced = granularity(65_539, 16)?;
    assert!(matches!(
        reported.common_multiple(forced),
        Err(PassError::ForcedGranularity { reported: at, forced: wanted })
            if at == vk::Extent2D { width: 65_537, height: 1 }
                && wanted == vk::Extent2D { width: 65_539, height: 16 }
    ));
    Ok(())
}
