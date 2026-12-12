// SPDX-License-Identifier: GPL-3.0-only
use super::*;
use lavashell_draw_shaders::BlendRoute;

fn overwrite(scissor: PixelRange) -> TestRun {
    DrawRun {
        route: BlendRoute::Overwrite,
        scissor,
        ..blended()
    }
}

fn clear_replaced_geometry<const N: usize>(
    target: usize,
    clear: PassClear,
    runs: [TestRun; N],
) -> TestStep {
    Step::Geometry {
        target,
        start: Some(PassStart::ClearReplaced(clear)),
        runs: runs.into_iter().map(GeometryRun::Draw).collect(),
    }
}

#[test]
fn full_cover_overwrite_upgrades_root_clear_render_area_to_discard() -> Result<(), GpuDrawError> {
    let runs = [
        numbered(0..1, overwrite(whole())),
        numbered(1..3, blended()),
    ];
    let events = walk(
        working_images(1, 0),
        &[clear_replaced_geometry(0, cleared(RED, whole()), runs)],
    )?;
    assert_eq!(
        events,
        [Event::Rendered {
            image: Image::Target(0),
            load: PassLoad::Discard,
            draws: vec![drawn(0..1), drawn(1..3)],
            written: whole(),
        }]
    );
    Ok(())
}

#[test]
fn full_cover_overwrite_upgrades_offscreen_clear_render_area_to_discard() -> Result<(), GpuDrawError>
{
    let region = left_half();
    let inside = pixels(4..20, 4..20);
    let runs = [
        numbered(0..1, overwrite(region.clone())),
        numbered(
            1..2,
            DrawRun {
                scissor: inside,
                ..blended()
            },
        ),
    ];
    let events = walk(
        working_images(2, 0),
        &[clear_replaced_geometry(
            1,
            cleared(RED, region.clone()),
            runs,
        )],
    )?;
    assert_eq!(
        events,
        [Event::Rendered {
            image: Image::Target(1),
            load: PassLoad::Discard,
            draws: vec![drawn(0..1), drawn(1..2)],
            written: region,
        }]
    );
    Ok(())
}

#[test]
fn later_draw_extending_past_clear_range_keeps_clear_render_area() -> Result<(), GpuDrawError> {
    let region = left_half();
    let extending = pixels(20..60, 0..48);
    let runs = [
        numbered(0..1, overwrite(region.clone())),
        numbered(
            1..2,
            DrawRun {
                scissor: extending,
                ..blended()
            },
        ),
    ];
    let events = walk(
        working_images(2, 0),
        &[clear_replaced_geometry(
            1,
            cleared(RED, region.clone()),
            runs,
        )],
    )?;
    assert_eq!(
        events,
        [Event::Rendered {
            image: Image::Target(1),
            load: PassLoad::ClearRenderArea(cleared(RED, region)),
            draws: vec![drawn(0..1), drawn(1..2)],
            written: pixels(0..60, 0..48),
        }]
    );
    Ok(())
}

#[test]
fn partial_root_clear_non_first_overwrite_and_partial_overwrite_do_not_discard()
-> Result<(), GpuDrawError> {
    let partial_root = walk(
        working_images(1, 0),
        &[clear_replaced_geometry(
            0,
            cleared(RED, left_half()),
            [numbered(0..1, overwrite(left_half()))],
        )],
    )?;
    assert_eq!(
        partial_root,
        [Event::Rendered {
            image: Image::Target(0),
            load: PassLoad::ClearRange(cleared(RED, left_half())),
            draws: vec![drawn(0..1)],
            written: left_half(),
        }]
    );

    let second_overwrite = walk(
        working_images(1, 0),
        &[clear_replaced_geometry(
            0,
            cleared(RED, whole()),
            [
                numbered(0..1, blended()),
                numbered(1..2, overwrite(whole())),
            ],
        )],
    )?;
    assert_eq!(
        second_overwrite,
        [Event::Rendered {
            image: Image::Target(0),
            load: PassLoad::ClearRenderArea(cleared(RED, whole())),
            draws: vec![drawn(0..1), drawn(1..2)],
            written: whole(),
        }]
    );

    let partial_overwrite = walk(
        working_images(1, 0),
        &[clear_replaced_geometry(
            0,
            cleared(RED, whole()),
            [numbered(0..1, overwrite(left_half()))],
        )],
    )?;
    assert_eq!(
        partial_overwrite,
        [Event::Rendered {
            image: Image::Target(0),
            load: PassLoad::ClearRenderArea(cleared(RED, whole())),
            draws: vec![drawn(0..1)],
            written: whole(),
        }]
    );

    let unreplaced_clear = walk(
        working_images(1, 0),
        &[cleared_geometry(
            0,
            cleared(RED, whole()),
            [numbered(0..1, overwrite(whole()))],
        )],
    )?;
    assert_eq!(
        unreplaced_clear,
        [Event::Rendered {
            image: Image::Target(0),
            load: PassLoad::ClearRenderArea(cleared(RED, whole())),
            draws: vec![drawn(0..1)],
            written: whole(),
        }]
    );
    Ok(())
}
