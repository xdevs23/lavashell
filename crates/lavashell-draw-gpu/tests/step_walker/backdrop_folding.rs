// SPDX-License-Identifier: GPL-3.0-only
use super::*;

#[test]
fn loading_geometry_pass_derives_render_area_from_run_scissors_while_clearing_keeps_clear_range()
-> Result<(), GpuDrawError> {
    let header_run = DrawRun {
        scissor: pixels(0..64, 0..10),
        ..numbered(0..1, blended())
    };
    let dock_run = DrawRun {
        scissor: pixels(8..56, 38..48),
        ..numbered(1..2, blended())
    };
    let steps = [
        cleared_geometry(0, cleared(RED, whole()), [header_run.clone()]),
        Step::Geometry {
            target: 0,
            start: None,
            runs: vec![GeometryRun::Draw(header_run)],
        },
        Step::Geometry {
            target: 0,
            start: None,
            runs: vec![GeometryRun::Draw(dock_run)],
        },
    ];
    let events = walk(working_images(1, 0), &steps)?;
    assert_eq!(
        events,
        [
            Event::Rendered {
                image: Image::Target(0),
                load: PassLoad::ClearRenderArea(cleared(RED, whole())),
                draws: vec![drawn(0..1)],
                written: whole(),
            },
            Event::Rendered {
                image: Image::Target(0),
                load: PassLoad::Keep,
                draws: vec![drawn(0..1)],
                written: pixels(0..64, 0..10),
            },
            Event::Rendered {
                image: Image::Target(0),
                load: PassLoad::Keep,
                draws: vec![drawn(1..2)],
                written: pixels(8..56, 38..48),
            },
        ]
    );
    Ok(())
}

fn backdrop_step(
    blur_area: PixelRange,
    run: TestRun,
    following: Vec<GeometryRun<StandInSampling>>,
) -> TestStep {
    Step::Backdrop {
        target: 0,
        fades: Vec::new(),
        blurs: BackdropBatch::one(BackdropDraw {
            written: blur_area.clone(),
            blur: BlurJob {
                read: blur_area.clone(),
                written: blur_area,
                four_x_levels: 0,
                two_x_levels: 0,
                edge: BlurEdgeMode::Clamp,
                radius: 1,
                kernel_at: 0,
            },
            run,
        }),
        following,
    }
}

#[test]
fn backdrop_with_following_geometry_folds_composite_and_draws_into_one_render_pass()
-> Result<(), GpuDrawError> {
    let blur_area = pixels(0..64, 0..12);
    let foreground_run = DrawRun {
        scissor: pixels(4..20, 2..10),
        ..numbered(8..9, blended())
    };
    let step = backdrop_step(
        blur_area.clone(),
        DrawRun {
            scissor: blur_area.clone(),
            ..numbered(7..8, blended())
        },
        vec![GeometryRun::Draw(foreground_run)],
    );
    let events = walk(
        working_images(1, 0),
        &[cleared_geometry(0, cleared(RED, whole()), []), step],
    )?;
    let rendered: Vec<_> = events
        .iter()
        .filter_map(|event| match event {
            Event::Rendered {
                image,
                load,
                draws,
                written,
            } => Some((*image, load.clone(), draws.clone(), written.clone())),
            _ => None,
        })
        .collect();
    assert_eq!(rendered.len(), 2);
    assert_eq!(rendered[1].0, Image::Target(0));
    assert_eq!(rendered[1].1, PassLoad::Keep);
    assert_eq!(rendered[1].2.len(), 2);
    assert_eq!(rendered[1].2[0].instances, 7..8);
    assert_eq!(rendered[1].2[0].layer, Some(View::Scratch(1)));
    assert_eq!(rendered[1].2[1], drawn(8..9));
    assert_eq!(rendered[1].3, blur_area);
    Ok(())
}

#[test]
fn backdrop_flushes_composite_before_following_destination_reading_run() -> Result<(), GpuDrawError>
{
    let blur_area = pixels(0..64, 0..12);
    let step = backdrop_step(
        blur_area.clone(),
        DrawRun {
            scissor: blur_area.clone(),
            ..numbered(7..8, blended())
        },
        vec![GeometryRun::Draw(numbered(8..9, reading()))],
    );
    let events = walk(
        working_images(1, 0),
        &[cleared_geometry(0, cleared(RED, whole()), []), step],
    )?;
    let rendered_position = events.iter().position(|event| {
        matches!(
            event,
            Event::Rendered {
                image: Image::Target(0),
                load: PassLoad::Keep,
                draws,
                ..
            } if draws.len() == 1 && draws[0].instances == (7..8)
        )
    });
    let copy_position = events.iter().position(|event| {
        matches!(
            event,
            Event::Copied {
                source: Image::Target(0),
                destination: Image::Copy,
                ..
            }
        )
    });
    let read_render_position = events.iter().position(|event| {
        matches!(
            event,
            Event::Rendered {
                image: Image::Target(0),
                load: PassLoad::Keep,
                draws,
                ..
            } if draws.len() == 1
                && draws[0].instances == (8..9)
                && draws[0].destination == Some(View::Of(Image::Copy))
        )
    });
    assert!(
        rendered_position
            .zip(copy_position)
            .is_some_and(|(rendered, copied)| rendered < copied)
    );
    assert!(
        copy_position
            .zip(read_render_position)
            .is_some_and(|(copied, read_render)| copied < read_render)
    );
    Ok(())
}

#[test]
fn backdrop_flushes_composite_before_following_program_sight_blur_reuses_scratch()
-> Result<(), GpuDrawError> {
    let blur_area = pixels(0..64, 0..12);
    let step = backdrop_step(
        blur_area.clone(),
        DrawRun {
            scissor: blur_area,
            ..numbered(7..8, blended())
        },
        vec![GeometryRun::Program {
            sight: sight(Vec::new(), Some(numbered(9..10, blended()))),
            runs: vec![numbered(10..11, blended())],
        }],
    );
    let events = walk(
        working_images(1, 1),
        &[cleared_geometry(0, cleared(RED, whole()), []), step],
    )?;
    let backdrop_render = events.iter().position(|event| {
        matches!(
            event,
            Event::Rendered {
                image: Image::Target(0),
                load: PassLoad::Keep,
                draws,
                ..
            } if draws.len() == 1
                && draws[0].instances == (7..8)
                && draws[0].layer == Some(View::Scratch(1))
        )
    });
    let sight_copy = events.iter().position(|event| {
        matches!(
            event,
            Event::Copied {
                source: Image::Target(0),
                destination: Image::Fade(0),
                ..
            }
        )
    });
    let sight_blur_into = events.iter().rposition(|event| {
        matches!(
            event,
            Event::BlurredInto {
                slot: ScratchSlot::First,
                ..
            }
        )
    });
    assert!(
        backdrop_render
            .zip(sight_copy)
            .is_some_and(|(rendered, copied)| rendered < copied)
    );
    assert!(
        sight_copy
            .zip(sight_blur_into)
            .is_some_and(|(copied, blurred)| copied < blurred)
    );
    Ok(())
}

#[test]
fn destination_reading_backdrop_with_following_runs_draws_following_separately()
-> Result<(), GpuDrawError> {
    let blur_area = pixels(0..64, 0..12);
    let foreground_run = DrawRun {
        scissor: pixels(4..20, 2..10),
        ..numbered(8..9, blended())
    };
    let step = backdrop_step(
        blur_area.clone(),
        DrawRun {
            scissor: blur_area.clone(),
            reads: Some(blur_area.clone()),
            ..numbered(7..8, reading_its_destination(blended()))
        },
        vec![GeometryRun::Draw(foreground_run)],
    );
    let events = walk(
        working_images(1, 0),
        &[cleared_geometry(0, cleared(RED, whole()), []), step],
    )?;
    let target_renders: Vec<_> = events
        .iter()
        .filter_map(|event| match event {
            Event::Rendered {
                image: Image::Target(0),
                load,
                draws,
                written,
            } => Some((load.clone(), draws.clone(), written.clone())),
            _ => None,
        })
        .collect();
    assert_eq!(target_renders.len(), 3);
    assert_eq!(target_renders[1].1.len(), 1);
    assert_eq!(target_renders[1].1[0].instances, 7..8);
    assert_eq!(
        target_renders[1].1[0].destination,
        Some(View::Of(Image::Copy))
    );
    assert_eq!(target_renders[1].2, blur_area);
    assert_eq!(target_renders[2].1, [drawn(8..9)]);
    assert_eq!(target_renders[2].2, pixels(4..20, 2..10));
    Ok(())
}
