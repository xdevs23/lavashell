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
                levels: 1,
                edge: BlurEdgeMode::Clamp,
                radius: 1,
                kernel_at: 0,
            },
            run: numbered(7..8, blended()),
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
                upsample: Some(HalfScaleUpsample {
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
            levels: 1,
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
                upsample: Some(HalfScaleUpsample {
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
                        levels: 1,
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
                upsample: Some(HalfScaleUpsample {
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
