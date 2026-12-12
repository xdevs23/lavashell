// SPDX-License-Identifier: GPL-3.0-only
use super::*;

#[test]
fn a_multilevel_blur_folds_its_final_upsample_into_the_sampled_layer_window()
-> Result<(), GpuDrawError> {
    let step = Step::Backdrop {
        target: 0,
        fades: Vec::new(),
        blurs: BackdropBatch::one(BackdropDraw {
            written: range(),
            blur: BlurJob {
                written: range(),
                read: range(),
                four_x_levels: 0,
                two_x_levels: 1,
                edge: BlurEdgeMode::Clamp,
                radius: 1,
                kernel_at: 0,
            },
            runs: vec![numbered(7..8, blended())],
        }),
        following: Vec::new(),
    };
    let events = walk(
        working_images(1, 0),
        &[cleared_geometry(0, cleared(RED, whole()), []), step],
    )?;
    let blur_passes = (events.iter())
        .filter(|event| matches!(event, Event::BlurredInto { .. }))
        .count();
    assert_eq!(blur_passes, 2);
    assert!(events.contains(&Event::Rendered {
        image: Image::Target(0),
        load: PassLoad::Keep,
        draws: vec![layered(
            7..8,
            View::Scratch(1),
            SampledWindow {
                offset: [13, 9],
                source_origin: [0, 0],
                valid: [0, 0, 23, 16],
                upsample: Some(UpsampledLayer {
                    scale: BlurScale::Half,
                    edge: BlurEdgeMode::Clamp,
                    source_size: [23, 16],
                }),
            },
        )],
        written: range(),
    }));
    Ok(())
}

#[test]
fn a_composite_with_folded_decal_blur_on_odd_dimensions_sets_half_scale_window()
-> Result<(), GpuDrawError> {
    let odd = pixels(5..50, 3..36);
    let step = Step::Composite {
        source: 1,
        destination: 0,
        bounds: odd.clone(),
        filter: None,
        blur: Some(BlurJob {
            read: odd.clone(),
            written: odd.clone(),
            four_x_levels: 0,
            two_x_levels: 1,
            edge: BlurEdgeMode::Decal,
            radius: 1,
            kernel_at: 0,
        }),
        run: DrawRun {
            scissor: odd.clone(),
            ..numbered(6..7, blended())
        },
    };
    let events = walk(
        working_images(2, 0),
        &[cleared_geometry(1, cleared(RED, odd.clone()), []), step],
    )?;
    let blur_passes = (events.iter())
        .filter(|event| matches!(event, Event::BlurredInto { .. }))
        .count();
    assert_eq!(blur_passes, 2);
    assert!(events.contains(&Event::Rendered {
        image: Image::Target(0),
        load: PassLoad::Keep,
        draws: vec![layered(
            6..7,
            View::Scratch(1),
            SampledWindow {
                offset: [5, 3],
                source_origin: [0, 0],
                valid: [0, 0, 23, 17],
                upsample: Some(UpsampledLayer {
                    scale: BlurScale::Half,
                    edge: BlurEdgeMode::Decal,
                    source_size: [23, 17],
                }),
            },
        )],
        written: odd,
    }));
    Ok(())
}

#[test]
fn a_program_sight_blur_uses_half_scale_for_blurred_over_and_direct_one_to_one_for_the_program()
-> Result<(), GpuDrawError> {
    let step = Step::Geometry {
        target: 0,
        start: Some(PassStart::Clear(cleared(RED, whole()))),
        runs: vec![GeometryRun::Program {
            sight: ProgramSight {
                fades: Vec::new(),
                read: range(),
                blur: Some(SightBlur {
                    job: BlurJob {
                        read: range(),
                        written: range(),
                        four_x_levels: 0,
                        two_x_levels: 1,
                        edge: BlurEdgeMode::Clamp,
                        radius: 1,
                        kernel_at: 0,
                    },
                    blurred_over: numbered(2..3, blended()),
                }),
            },
            runs: vec![numbered(4..5, blended())],
        }],
    };
    let events = walk(working_images(1, 1), &[step])?;
    assert!(events.contains(&Event::Rendered {
        image: Image::Fade(0),
        load: PassLoad::Keep,
        draws: vec![layered(
            2..3,
            View::Scratch(1),
            SampledWindow {
                offset: [13, 9],
                source_origin: [0, 0],
                valid: [0, 0, 23, 16],
                upsample: Some(UpsampledLayer {
                    scale: BlurScale::Half,
                    edge: BlurEdgeMode::Clamp,
                    source_size: [23, 16],
                }),
            },
        )],
        written: range(),
    }));
    assert!(events.contains(&Event::Rendered {
        image: Image::Target(0),
        load: PassLoad::Keep,
        draws: vec![layered(
            4..5,
            View::Of(Image::Fade(0)),
            SampledWindow {
                offset: [0, 0],
                source_origin: [0, 0],
                valid: READ_BOUNDS,
                upsample: None,
            },
        )],
        written: range(),
    }));
    Ok(())
}

#[test]
fn two_disjoint_four_x_backdrops_emit_six_blur_passes_and_quarter_scale_sampled_windows()
-> Result<(), GpuDrawError> {
    let extent = PixelExtent::new(1440, 3120)?;
    let full = extent.pixel_range();
    let header = pixels(0..1440, 0..413);
    let dock = pixels(42..1398, 2714..3078);
    let draw = |area: PixelRange, instances: Range<u32>| BackdropDraw {
        written: area.clone(),
        blur: BlurJob {
            read: area.clone(),
            written: area.clone(),
            four_x_levels: 2,
            two_x_levels: 1,
            edge: BlurEdgeMode::Clamp,
            radius: 2,
            kernel_at: 0,
        },
        runs: vec![DrawRun {
            scissor: area,
            ..numbered(instances, blended())
        }],
    };
    let step = Step::Backdrop {
        target: 0,
        fades: Vec::new(),
        blurs: BackdropBatch {
            first: draw(header.clone(), 1..2),
            more: vec![draw(dock.clone(), 2..3)],
        },
        following: Vec::new(),
    };
    let mut walker = StepWalker::new(EventLog::default(), working_images(1, 0), extent);
    walker.record(&cleared_geometry(0, cleared(RED, full), []))?;
    walker.record(&step)?;
    let events = std::mem::take(&mut walker.recorder().0);

    let blur_passes: Vec<_> = events
        .iter()
        .filter_map(|event| match event {
            Event::BlurredInto {
                step, draws, slot, ..
            } => Some((*step, draws.as_slice(), *slot)),
            Event::Sampled(_) | Event::Copied { .. } | Event::Rendered { .. } => None,
        })
        .collect();
    assert_eq!(blur_passes.len(), 6);
    assert_eq!(blur_passes[0].0, BlurStep::Downsample4);
    assert_eq!(blur_passes[0].1[0].written, pixels(0..360, 0..104));
    assert_eq!(blur_passes[0].1[1].written, pixels(0..339, 104..195));
    assert_eq!(blur_passes[1].0, BlurStep::Downsample4);
    assert_eq!(blur_passes[2].0, BlurStep::Downsample);
    assert_eq!(blur_passes[3].0, BlurStep::Convolve2d);
    assert_eq!(blur_passes[4].0, BlurStep::Upsample);
    assert_eq!(blur_passes[5].0, BlurStep::Upsample4);
    assert_eq!(blur_passes[5].2, ScratchSlot::Second);

    let rendered: Vec<_> = events
        .iter()
        .filter_map(|event| match event {
            Event::Rendered { draws, .. } => Some(draws.as_slice()),
            Event::Sampled(_) | Event::Copied { .. } | Event::BlurredInto { .. } => None,
        })
        .collect();
    assert_eq!(rendered.len(), 3);
    assert_eq!(
        rendered[1],
        [layered(
            1..2,
            View::Scratch(1),
            SampledWindow {
                offset: [0, 0],
                source_origin: [0, 0],
                valid: [0, 0, 360, 104],
                upsample: Some(UpsampledLayer {
                    scale: BlurScale::Quarter,
                    edge: BlurEdgeMode::Clamp,
                    source_size: [360, 104],
                }),
            },
        )]
    );
    assert_eq!(
        rendered[2],
        [layered(
            2..3,
            View::Scratch(1),
            SampledWindow {
                offset: [42, 2714],
                source_origin: [0, 104],
                valid: [0, 104, 339, 195],
                upsample: Some(UpsampledLayer {
                    scale: BlurScale::Quarter,
                    edge: BlurEdgeMode::Clamp,
                    source_size: [339, 91],
                }),
            },
        )]
    );
    Ok(())
}
