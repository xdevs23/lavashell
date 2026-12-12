// SPDX-License-Identifier: GPL-3.0-only
use super::{
    BackdropBatch, BackdropDraw, BlurJob, BlurPass, DrawRun, FadeBelow, GeometryRun, ProgramSight,
    Shading, SightBlur, Step,
};
use lavashell_draw::{BlendMode, BlurEdgeMode, PixelRange};
use lavashell_draw_shaders::{
    BlendRoute, BlurStep, Brushing, ExternalBrushing, MenuGroup, ShaderGroup,
};

fn job(levels: usize) -> BlurJob {
    let read = PixelRange {
        columns: 4..14,
        rows: 2..9,
    };
    BlurJob {
        written: read.clone(),
        read,
        four_x_levels: 0,
        two_x_levels: levels,
        edge: BlurEdgeMode::Clamp,
        radius: 3,
        kernel_at: 0,
    }
}

fn full_pass(step: BlurStep, size: [u32; 2]) -> BlurPass {
    BlurPass {
        step,
        size,
        written: PixelRange {
            columns: 0..size[0],
            rows: 0..size[1],
        },
    }
}

#[test]
fn a_blur_without_levels_convolves_the_read_size_only() {
    assert_eq!(
        job(0).pass_sequence(),
        [
            full_pass(BlurStep::ConvolveRows, [10, 7]),
            full_pass(BlurStep::ConvolveColumns, [10, 7]),
        ]
    );
}

#[test]
fn a_blur_downsamples_in_one_pass_per_level_and_upsamples_back_to_half_resolution() {
    assert_eq!(
        job(1).pass_sequence(),
        [
            full_pass(BlurStep::Downsample, [5, 4]),
            full_pass(BlurStep::ConvolveRows, [5, 4]),
            full_pass(BlurStep::ConvolveColumns, [5, 4]),
        ]
    );
    assert_eq!(
        job(2).pass_sequence(),
        [
            full_pass(BlurStep::Downsample, [5, 4]),
            full_pass(BlurStep::Downsample, [3, 2]),
            full_pass(BlurStep::Convolve2d, [3, 2]),
            full_pass(BlurStep::Upsample, [5, 4]),
        ]
    );
}

#[test]
fn a_blur_clips_convolution_and_upsample_passes_to_written_grown_by_upsample_reach() {
    let convolve_2d_job = BlurJob {
        read: PixelRange {
            columns: 0..100,
            rows: 0..100,
        },
        written: PixelRange {
            columns: 40..60,
            rows: 40..60,
        },
        four_x_levels: 0,
        two_x_levels: 2,
        edge: BlurEdgeMode::Clamp,
        radius: 2,
        kernel_at: 0,
    };
    assert_eq!(
        convolve_2d_job.pass_sequence(),
        [
            BlurPass {
                step: BlurStep::Downsample,
                size: [50, 50],
                written: PixelRange {
                    columns: 13..37,
                    rows: 13..37,
                },
            },
            BlurPass {
                step: BlurStep::Downsample,
                size: [25, 25],
                written: PixelRange {
                    columns: 7..18,
                    rows: 7..18,
                },
            },
            BlurPass {
                step: BlurStep::Convolve2d,
                size: [25, 25],
                written: PixelRange {
                    columns: 9..16,
                    rows: 9..16,
                },
            },
            BlurPass {
                step: BlurStep::Upsample,
                size: [50, 50],
                written: PixelRange {
                    columns: 19..31,
                    rows: 19..31,
                },
            },
        ]
    );

    let separable_job = BlurJob {
        read: PixelRange {
            columns: 0..100,
            rows: 0..100,
        },
        written: PixelRange {
            columns: 20..80,
            rows: 20..80,
        },
        four_x_levels: 0,
        two_x_levels: 1,
        edge: BlurEdgeMode::Clamp,
        radius: 3,
        kernel_at: 0,
    };
    assert_eq!(
        separable_job.pass_sequence(),
        [
            BlurPass {
                step: BlurStep::Downsample,
                size: [50, 50],
                written: PixelRange {
                    columns: 6..44,
                    rows: 6..44,
                },
            },
            BlurPass {
                step: BlurStep::ConvolveRows,
                size: [50, 50],
                written: PixelRange {
                    columns: 9..41,
                    rows: 6..44,
                },
            },
            BlurPass {
                step: BlurStep::ConvolveColumns,
                size: [50, 50],
                written: PixelRange {
                    columns: 9..41,
                    rows: 9..41,
                },
            },
        ]
    );
}

#[test]
fn a_four_x_pyramid_uses_quarter_scratch_and_six_passes_for_sigma_56_header() {
    let header = PixelRange {
        columns: 0..1440,
        rows: 0..413,
    };
    let blur = BlurJob {
        read: header.clone(),
        written: header,
        four_x_levels: 2,
        two_x_levels: 1,
        edge: BlurEdgeMode::Clamp,
        radius: 6,
        kernel_at: 0,
    };
    assert_eq!(blur.scratch_size(), [360, 104]);
    assert_eq!(
        blur.pass_sequence(),
        [
            full_pass(BlurStep::Downsample4, [360, 104]),
            full_pass(BlurStep::Downsample4, [90, 26]),
            full_pass(BlurStep::Downsample, [45, 13]),
            full_pass(BlurStep::Convolve2d, [45, 13]),
            full_pass(BlurStep::Upsample, [90, 26]),
            full_pass(BlurStep::Upsample4, [360, 104]),
        ]
    );
}

#[test]
fn a_four_x_pyramid_clips_convolution_and_upsample_passes_with_exact_four_x_source_reach() {
    let blur = BlurJob {
        read: PixelRange {
            columns: 0..160,
            rows: 0..160,
        },
        written: PixelRange {
            columns: 64..96,
            rows: 64..96,
        },
        four_x_levels: 2,
        two_x_levels: 0,
        edge: BlurEdgeMode::Clamp,
        radius: 2,
        kernel_at: 0,
    };
    assert_eq!(blur.scratch_size(), [40, 40]);
    assert_eq!(
        blur.pass_sequence(),
        [
            BlurPass {
                step: BlurStep::Downsample4,
                size: [40, 40],
                written: PixelRange {
                    columns: 4..36,
                    rows: 4..36,
                },
            },
            BlurPass {
                step: BlurStep::Downsample4,
                size: [10, 10],
                written: PixelRange {
                    columns: 1..9,
                    rows: 1..9,
                },
            },
            BlurPass {
                step: BlurStep::Convolve2d,
                size: [10, 10],
                written: PixelRange {
                    columns: 3..7,
                    rows: 3..7,
                },
            },
            BlurPass {
                step: BlurStep::Upsample4,
                size: [40, 40],
                written: PixelRange {
                    columns: 15..25,
                    rows: 15..25,
                },
            },
        ]
    );
}

fn draw_run(shading: Shading<()>, index: u32) -> DrawRun<()> {
    DrawRun {
        shading,
        mode: BlendMode::SrcOver,
        route: BlendRoute::SingleSource(BlendMode::SrcOver),
        instances: index..(index + 1),
        reads: None,
        scissor: PixelRange {
            columns: 0..10,
            rows: 0..10,
        },
        mask: None,
        image: None,
    }
}

#[test]
fn runs_mut_visits_and_updates_every_run_across_geometry_backdrop_and_composite_steps() {
    let rects = Shading::Built(Brushing::Shape, MenuGroup::Rects.group());
    let full = Shading::Built(Brushing::Shape, ShaderGroup::full());
    let external = Shading::External(ExternalBrushing::Image, ());
    let range = PixelRange {
        columns: 0..10,
        rows: 0..10,
    };

    let mut steps = [
        Step::Geometry {
            target: 0,
            start: None,
            runs: vec![
                GeometryRun::Draw(draw_run(rects, 0)),
                GeometryRun::Program {
                    sight: ProgramSight {
                        fades: vec![FadeBelow {
                            below: 0,
                            mix: draw_run(rects, 1),
                        }],
                        read: range.clone(),
                        blur: Some(SightBlur {
                            job: job(1),
                            blurred_over: draw_run(rects, 2),
                        }),
                    },
                    runs: vec![draw_run(external, 3)],
                },
            ],
        },
        Step::Backdrop {
            target: 0,
            fades: vec![FadeBelow {
                below: 0,
                mix: draw_run(rects, 4),
            }],
            blurs: BackdropBatch::one(BackdropDraw {
                written: range.clone(),
                blur: job(1),
                runs: vec![draw_run(rects, 5)],
            }),
            following: vec![
                GeometryRun::Draw(draw_run(rects, 6)),
                GeometryRun::Program {
                    sight: ProgramSight {
                        fades: vec![FadeBelow {
                            below: 0,
                            mix: draw_run(rects, 7),
                        }],
                        read: range.clone(),
                        blur: Some(SightBlur {
                            job: job(1),
                            blurred_over: draw_run(rects, 8),
                        }),
                    },
                    runs: vec![draw_run(external, 9)],
                },
            ],
        },
        Step::Composite {
            source: 1,
            destination: 0,
            bounds: range,
            filter: Some(draw_run(rects, 10)),
            blur: None,
            run: draw_run(rects, 11),
        },
    ];

    let expected_order: Vec<u32> = steps
        .iter()
        .flat_map(Step::runs)
        .map(|run| run.instances.start)
        .collect();
    assert_eq!(expected_order, vec![0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11]);

    let mut visited_order = Vec::new();
    for step in &mut steps {
        for run in step.runs_mut() {
            visited_order.push(run.instances.start);
            if matches!(run.shading, Shading::Built(Brushing::Shape, _)) {
                run.shading = full;
            }
        }
    }
    assert_eq!(visited_order, expected_order);

    let updated: Vec<Shading<()>> = steps
        .iter()
        .flat_map(Step::runs)
        .map(|run| run.shading)
        .collect();
    assert_eq!(
        updated,
        vec![
            full, full, full, external, full, full, full, full, full, external, full, full
        ]
    );
}

#[test]
fn backdrop_draw_reads_destination_checks_every_run() {
    let range = PixelRange {
        columns: 0..16,
        rows: 0..16,
    };
    let rects = Shading::Built(Brushing::Layer, MenuGroup::Rects.group());
    let non_reading = BackdropDraw {
        written: range.clone(),
        blur: job(1),
        runs: vec![draw_run(rects, 0), draw_run(rects, 1)],
    };
    assert!(!non_reading.reads_destination());

    let mut reading_run = draw_run(rects, 2);
    reading_run.reads = Some(range.clone());
    let mixed = BackdropDraw {
        written: range,
        blur: job(1),
        runs: vec![draw_run(rects, 0), reading_run],
    };
    assert!(mixed.reads_destination());
}
