// SPDX-License-Identifier: GPL-3.0-only
use super::*;

fn walk_in(
    extent: PixelExtent,
    images: WorkingImages<Image>,
    steps: &[TestStep],
) -> Result<Vec<Event>, GpuDrawError> {
    let mut walker = StepWalker::new(EventLog::default(), images, extent);
    for step in steps {
        walker.record(step)?;
    }
    Ok(std::mem::take(&mut walker.recorder().0))
}

fn backdrop_draw(
    area: PixelRange,
    levels: usize,
    instances: Range<u32>,
) -> BackdropDraw<StandInSampling> {
    BackdropDraw {
        written: area.clone(),
        blur: BlurJob {
            read: area.clone(),
            written: area.clone(),
            levels,
            edge: BlurEdgeMode::Clamp,
            radius: 2,
            kernel_at: 0,
        },
        run: DrawRun {
            scissor: area,
            ..numbered(instances, blended())
        },
    }
}

fn half_clamp_window(
    offset: [i32; 2],
    source_origin: [i32; 2],
    valid: [i32; 4],
    source_size: [u32; 2],
) -> SampledWindow {
    SampledWindow {
        offset,
        source_origin,
        valid,
        upsample: Some(HalfScaleUpsample {
            edge: BlurEdgeMode::Clamp,
            source_size,
        }),
    }
}

#[test]
fn two_disjoint_five_level_backdrops_and_following_emit_eleven_shared_blur_passes_and_one_root_pass()
-> Result<(), GpuDrawError> {
    let extent = PixelExtent::new(1440, 3120)?;
    let full = extent.pixel_range();
    let header = pixels(0..1440, 0..413);
    let dock = pixels(42..1398, 2714..3078);
    let foreground = DrawRun {
        scissor: pixels(100..200, 20..80),
        ..numbered(3..4, blended())
    };
    let step = Step::Backdrop {
        target: 0,
        fades: Vec::new(),
        blurs: BackdropBatch {
            first: backdrop_draw(header, 5, 1..2),
            more: vec![backdrop_draw(dock, 5, 2..3)],
        },
        following: vec![GeometryRun::Draw(foreground)],
    };
    let events = walk_in(
        extent,
        working_images(1, 0),
        &[cleared_geometry(0, cleared(RED, full), []), step],
    )?;

    let blur_passes: Vec<_> = events
        .iter()
        .filter_map(|event| match event {
            Event::BlurredInto {
                step,
                source,
                draws,
                slot,
            } => Some((*step, *source, draws.as_slice(), *slot)),
            Event::Sampled(_) | Event::Copied { .. } | Event::Rendered { .. } => None,
        })
        .collect();
    assert_eq!(blur_passes.len(), 11);
    for (_, _, draws, _) in &blur_passes {
        assert_eq!(draws.len(), 2);
    }

    assert_eq!(blur_passes[0].0, BlurStep::Downsample);
    assert_eq!(blur_passes[0].1, View::Of(Image::Target(0)));
    assert_eq!(blur_passes[0].3, ScratchSlot::First);
    assert_eq!(blur_passes[0].2[0].destination_offset, [0, 0]);
    assert_eq!(blur_passes[0].2[0].written, pixels(0..720, 0..207));
    assert_eq!(blur_passes[0].2[1].destination_offset, [0, 207]);
    assert_eq!(blur_passes[0].2[1].written, pixels(0..678, 207..389));

    assert_eq!(blur_passes[4].0, BlurStep::Downsample);
    assert_eq!(blur_passes[4].2[0].destination_offset, [0, 0]);
    assert_eq!(blur_passes[4].2[0].written, pixels(0..45, 0..13));
    assert_eq!(blur_passes[4].2[1].destination_offset, [0, 13]);
    assert_eq!(blur_passes[4].2[1].written, pixels(0..43, 13..25));

    assert_eq!(blur_passes[10].0, BlurStep::Upsample);
    assert_eq!(blur_passes[10].3, ScratchSlot::First);
    assert_eq!(blur_passes[10].2[0].destination_offset, [0, 0]);
    assert_eq!(blur_passes[10].2[1].destination_offset, [0, 207]);

    let rendered: Vec<_> = events
        .iter()
        .filter_map(|event| match event {
            Event::Rendered {
                image,
                load,
                draws,
                written,
            } => Some((*image, load.clone(), draws.as_slice(), written.clone())),
            Event::Sampled(_) | Event::Copied { .. } | Event::BlurredInto { .. } => None,
        })
        .collect();
    assert_eq!(rendered.len(), 2);
    assert_eq!(rendered[1].0, Image::Target(0));
    assert_eq!(rendered[1].1, PassLoad::Keep);
    assert_eq!(
        rendered[1].2,
        [
            layered(
                1..2,
                View::Scratch(0),
                half_clamp_window([0, 0], [0, 0], [0, 0, 720, 207], [720, 207]),
            ),
            layered(
                2..3,
                View::Scratch(0),
                half_clamp_window([42, 2714], [0, 207], [0, 207, 678, 389], [678, 182]),
            ),
            drawn(3..4),
        ]
    );
    Ok(())
}

#[test]
fn side_by_side_disjoint_backdrops_pack_horizontally_in_scratch() -> Result<(), GpuDrawError> {
    let extent = PixelExtent::new(1000, 400)?;
    let full = extent.pixel_range();
    let left = pixels(0..300, 0..400);
    let right = pixels(700..1000, 0..400);
    let step = Step::Backdrop {
        target: 0,
        fades: Vec::new(),
        blurs: BackdropBatch {
            first: backdrop_draw(left, 1, 1..2),
            more: vec![backdrop_draw(right, 1, 2..3)],
        },
        following: Vec::new(),
    };
    let events = walk_in(
        extent,
        working_images(1, 0),
        &[cleared_geometry(0, cleared(RED, full), []), step],
    )?;

    let blur_passes: Vec<_> = events
        .iter()
        .filter_map(|event| match event {
            Event::BlurredInto { draws, .. } => Some(draws.as_slice()),
            Event::Sampled(_) | Event::Copied { .. } | Event::Rendered { .. } => None,
        })
        .collect();
    assert_eq!(blur_passes.len(), 3);
    assert_eq!(blur_passes[0][0].destination_offset, [0, 0]);
    assert_eq!(blur_passes[0][0].written, pixels(0..150, 0..200));
    assert_eq!(blur_passes[0][1].destination_offset, [150, 0]);
    assert_eq!(blur_passes[0][1].written, pixels(150..300, 0..200));

    let rendered: Vec<_> = events
        .iter()
        .filter_map(|event| match event {
            Event::Rendered { draws, .. } => Some(draws.as_slice()),
            Event::Sampled(_) | Event::Copied { .. } | Event::BlurredInto { .. } => None,
        })
        .collect();
    assert_eq!(rendered.len(), 2);
    assert_eq!(
        rendered[1],
        [
            layered(
                1..2,
                View::Scratch(0),
                SampledWindow {
                    offset: [0, 0],
                    source_origin: [0, 0],
                    valid: [0, 0, 150, 200],
                    upsample: Some(HalfScaleUpsample {
                        edge: BlurEdgeMode::Clamp,
                        source_size: [150, 200],
                    }),
                },
            ),
            layered(
                2..3,
                View::Scratch(0),
                SampledWindow {
                    offset: [700, 0],
                    source_origin: [150, 0],
                    valid: [150, 0, 300, 200],
                    upsample: Some(HalfScaleUpsample {
                        edge: BlurEdgeMode::Clamp,
                        source_size: [150, 200],
                    }),
                },
            ),
        ]
    );
    Ok(())
}

#[test]
fn destination_reading_backdrop_in_multi_entry_step_stays_unbatched() -> Result<(), GpuDrawError> {
    let extent = PixelExtent::new(400, 800)?;
    let full = extent.pixel_range();
    let top = pixels(0..400, 0..100);
    let bottom = pixels(0..400, 700..800);
    let mut reading_bottom = backdrop_draw(bottom.clone(), 1, 2..3);
    reading_bottom.run = DrawRun {
        scissor: bottom.clone(),
        reads: Some(bottom),
        ..numbered(2..3, reading_its_destination(blended()))
    };
    let step = Step::Backdrop {
        target: 0,
        fades: Vec::new(),
        blurs: BackdropBatch {
            first: backdrop_draw(top, 1, 1..2),
            more: vec![reading_bottom],
        },
        following: Vec::new(),
    };
    let events = walk_in(
        extent,
        working_images(1, 0),
        &[cleared_geometry(0, cleared(RED, full), []), step],
    )?;
    let blur_passes: Vec<_> = events
        .iter()
        .filter_map(|event| match event {
            Event::BlurredInto { draws, .. } => Some(draws.len()),
            Event::Sampled(_) | Event::Copied { .. } | Event::Rendered { .. } => None,
        })
        .collect();
    assert_eq!(blur_passes, [1, 1, 1, 1, 1, 1]);
    Ok(())
}
