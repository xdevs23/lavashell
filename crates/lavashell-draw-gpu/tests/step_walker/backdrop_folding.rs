// SPDX-License-Identifier: GPL-3.0-only
use super::*;
use lavashell_draw_shaders::BlendRoute;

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
            runs: vec![run],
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

#[test]
fn multi_run_backdrop_draws_reading_rim_then_fuses_overwrite_interior_with_following()
-> Result<(), GpuDrawError> {
    let blur_area = pixels(0..64, 0..24);
    let rim_run = DrawRun {
        scissor: blur_area.clone(),
        reads: Some(blur_area.clone()),
        ..numbered(6..7, reading_its_destination(blended()))
    };
    let interior_run = DrawRun {
        scissor: pixels(8..56, 4..20),
        route: BlendRoute::Overwrite,
        ..numbered(7..8, blended())
    };
    let foreground_run = DrawRun {
        scissor: pixels(12..30, 6..18),
        ..numbered(8..9, blended())
    };
    let step = Step::Backdrop {
        target: 0,
        fades: Vec::new(),
        blurs: BackdropBatch::one(BackdropDraw {
            written: blur_area.clone(),
            blur: BlurJob {
                read: blur_area.clone(),
                written: blur_area.clone(),
                four_x_levels: 0,
                two_x_levels: 0,
                edge: BlurEdgeMode::Clamp,
                radius: 1,
                kernel_at: 0,
            },
            runs: vec![rim_run, interior_run],
        }),
        following: vec![GeometryRun::Draw(foreground_run)],
    };
    let events = walk(
        working_images(1, 0),
        &[cleared_geometry(0, cleared(RED, whole()), []), step],
    )?;
    let target_renders: Vec<_> = events
        .iter()
        .filter_map(|event| match event {
            Event::Rendered {
                image: Image::Target(0),
                draws,
                written,
                ..
            } => Some((draws.clone(), written.clone())),
            _ => None,
        })
        .collect();
    assert_eq!(target_renders.len(), 3);
    assert_eq!(target_renders[1].0.len(), 1);
    assert_eq!(target_renders[1].0[0].instances, 6..7);
    assert_eq!(
        target_renders[1].0[0].destination,
        Some(View::Of(Image::Copy))
    );
    assert_eq!(target_renders[2].0.len(), 2);
    assert_eq!(target_renders[2].0[0].instances, 7..8);
    assert_eq!(target_renders[2].0[1].instances, 8..9);
    assert_eq!(target_renders[2].1, pixels(8..56, 4..20));
    Ok(())
}

#[test]
fn multi_run_batched_backdrops_seed_written_region_to_keep_disjoint_runs_in_one_cluster()
-> Result<(), GpuDrawError> {
    let extent = PixelExtent::new(400, 800)?;
    let full = extent.pixel_range();
    let top = pixels(0..400, 0..100);
    let bottom = pixels(0..400, 700..800);
    let make_backdrop =
        |area: PixelRange, left: PixelRange, right: PixelRange, base: u32| BackdropDraw {
            written: area.clone(),
            blur: BlurJob {
                read: area.clone(),
                written: area,
                four_x_levels: 0,
                two_x_levels: 2,
                edge: BlurEdgeMode::Clamp,
                radius: 2,
                kernel_at: 0,
            },
            runs: vec![
                DrawRun {
                    scissor: left,
                    route: BlendRoute::Overwrite,
                    ..numbered(base..base + 1, blended())
                },
                DrawRun {
                    scissor: right,
                    ..numbered(base + 1..base + 2, blended())
                },
            ],
        };
    let step = Step::Backdrop {
        target: 0,
        fades: Vec::new(),
        blurs: BackdropBatch {
            first: make_backdrop(
                top.clone(),
                pixels(20..380, 0..100),
                pixels(0..20, 0..20),
                1,
            ),
            more: vec![make_backdrop(
                bottom.clone(),
                pixels(20..380, 700..800),
                pixels(0..20, 700..720),
                3,
            )],
        },
        following: Vec::new(),
    };
    let mut walker = StepWalker::new(EventLog::default(), working_images(1, 0), extent);
    walker.record(&cleared_geometry(0, cleared(RED, full), []))?;
    walker.record(&step)?;
    let events = std::mem::take(&mut walker.recorder().0);
    let resumed: Vec<_> = events
        .iter()
        .filter_map(|event| match event {
            Event::Rendered {
                image: Image::Target(0),
                load: PassLoad::Keep,
                draws,
                written,
            } => Some((draws.len(), written.clone())),
            _ => None,
        })
        .collect();
    assert_eq!(resumed, [(2, top), (2, bottom)]);
    Ok(())
}
