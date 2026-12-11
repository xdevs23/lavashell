// SPDX-License-Identifier: GPL-3.0-only
#![forbid(unsafe_code)]

use lavashell_draw::{BlurEdgeMode, PixelExtent, PixelRange};
use lavashell_draw_gpu::{
    BlurJob, BlurPass, BlurSourceWindow, CopyOutside, DrawInputs, DrawRun, GeometryRun,
    GpuDrawError, HalfScaleUpsample, PassClear, PassLoad, PassStart, ProgramSight, RenderedPass,
    SampledWindow, ScratchSlot, SightBlur, Step, StepRecorder, StepWalker, WorkingImages,
};
use lavashell_test_draw_gpu::StandInSampling;
use lavashell_test_draw_gpu::steps::{
    backdrop, blended, composite, copy_of, fades, range, reading, reading_its_destination, sight,
};
use std::ops::Range;

type TestStep = Step<StandInSampling>;
type TestRun = DrawRun<StandInSampling>;

const RED: [f32; 4] = [1.0, 0.0, 0.0, 1.0];
const TRANSPARENT: [f32; 4] = [0.0; 4];
const READ_BOUNDS: [i32; 4] = [13, 9, 58, 41];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Image {
    Target(usize),
    Fade(usize),
    Copy,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum View {
    Of(Image),
    Scratch(usize),
}

#[derive(Clone, Debug, PartialEq)]
struct Drawn {
    instances: Range<u32>,
    window: Option<SampledWindow>,
    layer: Option<View>,
    destination: Option<View>,
}

#[derive(Clone, Debug, PartialEq)]
enum Event {
    Sampled(View),
    Copied {
        source: Image,
        destination: Image,
        range: PixelRange,
        outside: CopyOutside,
    },
    BlurredInto {
        source: View,
        window: BlurSourceWindow,
        slot: ScratchSlot,
    },
    Rendered {
        image: Image,
        load: PassLoad,
        draws: Vec<Drawn>,
        written: PixelRange,
    },
}

#[derive(Default)]
struct EventLog(Vec<Event>);

impl StepRecorder for EventLog {
    type Sampling = StandInSampling;
    type Image = Image;
    type View = View;
    type Draw = Drawn;
    type Error = GpuDrawError;

    fn view_of(&self, image: Image) -> View {
        View::Of(image)
    }

    fn ready_to_sample(&mut self, view: &View) -> Result<(), GpuDrawError> {
        self.0.push(Event::Sampled(*view));
        Ok(())
    }

    fn copy_range(
        &mut self,
        source: Image,
        destination: Image,
        range: &PixelRange,
        outside: CopyOutside,
    ) -> Result<(), GpuDrawError> {
        self.0.push(Event::Copied {
            source,
            destination,
            range: range.clone(),
            outside,
        });
        Ok(())
    }

    fn scratch_view(&self, slot: ScratchSlot) -> Result<View, GpuDrawError> {
        Ok(View::Scratch(slot.index()))
    }

    fn blur_pass(
        &mut self,
        _: &BlurPass,
        source: &View,
        window: BlurSourceWindow,
        slot: ScratchSlot,
        _: &BlurJob,
    ) -> Result<(), GpuDrawError> {
        self.0.push(Event::BlurredInto {
            source: *source,
            window,
            slot,
        });
        Ok(())
    }

    fn prepare(
        &mut self,
        run: &TestRun,
        inputs: DrawInputs<'_, View>,
    ) -> Result<Drawn, GpuDrawError> {
        Ok(Drawn {
            instances: run.instances.clone(),
            window: inputs.window,
            layer: inputs.layer.copied(),
            destination: inputs.destination,
        })
    }

    fn render(&mut self, image: Image, pass: RenderedPass<Drawn>) -> Result<(), GpuDrawError> {
        self.0.push(Event::Rendered {
            image,
            load: pass.load,
            draws: pass.draws,
            written: pass.written,
        });
        Ok(())
    }
}

fn working_images(targets: usize, fade_views: usize) -> WorkingImages<Image> {
    WorkingImages {
        targets: (0..targets).map(Image::Target).collect(),
        fade_views: (0..fade_views).map(Image::Fade).collect(),
        destination_copy: Some(Image::Copy),
    }
}

fn walk(images: WorkingImages<Image>, steps: &[TestStep]) -> Result<Vec<Event>, GpuDrawError> {
    let mut walker = StepWalker::new(EventLog::default(), images, PixelExtent::new(64, 48)?);
    for step in steps {
        walker.record(step)?;
    }
    Ok(std::mem::take(&mut walker.recorder().0))
}

fn pixels(columns: Range<u32>, rows: Range<u32>) -> PixelRange {
    PixelRange { columns, rows }
}

fn whole() -> PixelRange {
    pixels(0..64, 0..48)
}

fn left_half() -> PixelRange {
    pixels(0..32, 0..48)
}

fn cleared(color: [f32; 4], range: PixelRange) -> PassClear {
    PassClear { color, range }
}

fn numbered(instances: Range<u32>, run: TestRun) -> TestRun {
    DrawRun { instances, ..run }
}

fn drawn(instances: Range<u32>) -> Drawn {
    Drawn {
        instances,
        window: None,
        layer: None,
        destination: None,
    }
}

fn layered(instances: Range<u32>, view: View, window: SampledWindow) -> Drawn {
    Drawn {
        window: Some(window),
        layer: Some(view),
        ..drawn(instances)
    }
}

const fn unmoved(valid: [i32; 4]) -> SampledWindow {
    SampledWindow {
        offset: [0, 0],
        valid,
        upsample: None,
    }
}

fn cleared_geometry(
    target: usize,
    clear: PassClear,
    runs: impl IntoIterator<Item = TestRun>,
) -> TestStep {
    Step::Geometry {
        target,
        start: Some(PassStart::Clear(clear)),
        runs: runs.into_iter().map(GeometryRun::Draw).collect(),
    }
}

fn blurred(read: PixelRange) -> TestStep {
    Step::Backdrop {
        target: 0,
        written: read.clone(),
        fades: Vec::new(),
        blur: BlurJob {
            written: read.clone(),
            read,
            levels: 0,
            edge: BlurEdgeMode::Clamp,
            radius: 1,
            kernel_at: 0,
        },
        run: numbered(7..8, blended()),
        following: Vec::new(),
    }
}

#[test]
fn a_clear_over_the_whole_root_clears_the_render_area_with_the_draws_batched_after_it()
-> Result<(), GpuDrawError> {
    let runs = [numbered(0..2, blended()), numbered(2..3, blended())];
    let events = walk(
        working_images(1, 0),
        &[cleared_geometry(0, cleared(RED, whole()), runs)],
    )?;
    assert_eq!(
        events,
        [Event::Rendered {
            image: Image::Target(0),
            load: PassLoad::ClearRenderArea(cleared(RED, whole())),
            draws: vec![drawn(0..2), drawn(2..3)],
            written: whole(),
        }]
    );
    Ok(())
}

#[test]
fn a_partial_clear_of_the_root_clears_only_its_range_and_writes_it_with_the_draws()
-> Result<(), GpuDrawError> {
    let events = walk(
        working_images(1, 0),
        &[cleared_geometry(0, cleared(RED, left_half()), [blended()])],
    )?;
    assert_eq!(
        events,
        [Event::Rendered {
            image: Image::Target(0),
            load: PassLoad::ClearRange(cleared(RED, left_half())),
            draws: vec![drawn(0..1)],
            written: pixels(0..58, 0..48),
        }]
    );
    Ok(())
}

#[test]
fn a_partial_clear_of_an_offscreen_target_clears_the_whole_render_area() -> Result<(), GpuDrawError>
{
    let events = walk(
        working_images(2, 0),
        &[cleared_geometry(1, cleared(RED, left_half()), [])],
    )?;
    assert_eq!(
        events,
        [Event::Rendered {
            image: Image::Target(1),
            load: PassLoad::ClearRenderArea(cleared(RED, left_half())),
            draws: Vec::new(),
            written: left_half(),
        }]
    );
    Ok(())
}

#[test]
fn a_root_pass_that_clears_and_draws_no_pixels_is_not_recorded() -> Result<(), GpuDrawError> {
    let nothing = pixels(5..5, 0..48);
    let unseen = DrawRun {
        scissor: nothing.clone(),
        ..blended()
    };
    let events = walk(
        working_images(1, 0),
        &[cleared_geometry(0, cleared(RED, nothing), [unseen])],
    )?;
    assert_eq!(events, []);
    Ok(())
}

#[test]
fn a_run_writing_no_pixels_is_left_out_of_the_pass_it_shares() -> Result<(), GpuDrawError> {
    let unseen = DrawRun {
        scissor: pixels(5..5, 0..48),
        ..numbered(1..2, blended())
    };
    let events = walk(
        working_images(1, 0),
        &[cleared_geometry(
            0,
            cleared(RED, left_half()),
            [numbered(0..1, blended()), unseen],
        )],
    )?;
    assert_eq!(
        events,
        [Event::Rendered {
            image: Image::Target(0),
            load: PassLoad::ClearRange(cleared(RED, left_half())),
            draws: vec![drawn(0..1)],
            written: pixels(0..58, 0..48),
        }]
    );
    Ok(())
}

#[test]
fn a_root_pass_with_an_empty_clear_keeps_the_pixels_below_its_draws() -> Result<(), GpuDrawError> {
    let events = walk(
        working_images(1, 0),
        &[cleared_geometry(
            0,
            cleared(RED, pixels(5..5, 0..48)),
            [blended()],
        )],
    )?;
    assert_eq!(
        events,
        [Event::Rendered {
            image: Image::Target(0),
            load: PassLoad::Keep,
            draws: vec![drawn(0..1)],
            written: range(),
        }]
    );
    Ok(())
}

#[test]
fn a_draw_reading_its_destination_flushes_the_batch_and_copies_the_destination_before_it()
-> Result<(), GpuDrawError> {
    let runs = [
        numbered(0..1, blended()),
        numbered(1..2, reading()),
        numbered(2..3, blended()),
    ];
    let events = walk(
        working_images(1, 0),
        &[cleared_geometry(0, cleared(RED, left_half()), runs)],
    )?;
    assert_eq!(
        events,
        [
            Event::Rendered {
                image: Image::Target(0),
                load: PassLoad::ClearRange(cleared(RED, left_half())),
                draws: vec![drawn(0..1)],
                written: pixels(0..58, 0..48),
            },
            Event::Copied {
                source: Image::Target(0),
                destination: Image::Copy,
                range: range(),
                outside: CopyOutside::Discard,
            },
            Event::Sampled(View::Of(Image::Copy)),
            Event::Rendered {
                image: Image::Target(0),
                load: PassLoad::Keep,
                draws: vec![Drawn {
                    destination: Some(View::Of(Image::Copy)),
                    ..drawn(1..2)
                }],
                written: range(),
            },
            Event::Rendered {
                image: Image::Target(0),
                load: PassLoad::Keep,
                draws: vec![drawn(2..3)],
                written: range(),
            },
        ]
    );
    Ok(())
}

#[test]
fn a_copied_start_clears_its_range_and_copies_only_what_the_source_holds_valid()
-> Result<(), GpuDrawError> {
    let events = walk(
        working_images(2, 0),
        &[
            cleared_geometry(0, cleared(RED, left_half()), []),
            copy_of(),
        ],
    )?;
    assert_eq!(
        events,
        [
            Event::Rendered {
                image: Image::Target(0),
                load: PassLoad::ClearRange(cleared(RED, left_half())),
                draws: Vec::new(),
                written: left_half(),
            },
            Event::Rendered {
                image: Image::Target(1),
                load: PassLoad::ClearRenderArea(cleared(TRANSPARENT, range())),
                draws: Vec::new(),
                written: range(),
            },
            Event::Copied {
                source: Image::Target(0),
                destination: Image::Target(1),
                range: pixels(13..32, 9..41),
                outside: CopyOutside::Keep,
            },
        ]
    );
    Ok(())
}

#[test]
fn a_program_without_fades_sees_a_copy_of_its_target_valid_where_the_target_was()
-> Result<(), GpuDrawError> {
    let step = Step::Geometry {
        target: 0,
        start: Some(PassStart::Clear(cleared(RED, left_half()))),
        runs: vec![GeometryRun::Program {
            sight: sight(Vec::new(), None),
            runs: vec![numbered(4..5, blended())],
        }],
    };
    let events = walk(working_images(1, 1), &[step])?;
    assert_eq!(
        events,
        [
            Event::Rendered {
                image: Image::Target(0),
                load: PassLoad::ClearRange(cleared(RED, left_half())),
                draws: Vec::new(),
                written: left_half(),
            },
            Event::Copied {
                source: Image::Target(0),
                destination: Image::Fade(0),
                range: range(),
                outside: CopyOutside::Discard,
            },
            Event::Sampled(View::Of(Image::Fade(0))),
            Event::Rendered {
                image: Image::Target(0),
                load: PassLoad::Keep,
                draws: vec![layered(
                    4..5,
                    View::Of(Image::Fade(0)),
                    unmoved([13, 9, 32, 41])
                )],
                written: range(),
            },
        ]
    );
    Ok(())
}

#[test]
fn fades_alternate_between_two_views_and_the_blur_reads_the_last_mix() -> Result<(), GpuDrawError> {
    let mixes = [1..2, 2..3, 3..4].map(|instances| numbered(instances, blended()));
    let step = backdrop(fades(mixes), numbered(7..8, blended()));
    let events = walk(working_images(4, 2), &[step])?;
    let mix = |below: usize, view: usize, seen: Image, valid: [i32; 4]| {
        let instances = u32::try_from(below).map_or(0..0, |below| below..below + 1);
        [
            Event::Copied {
                source: Image::Target(below),
                destination: Image::Fade(view),
                range: range(),
                outside: CopyOutside::Discard,
            },
            Event::Sampled(View::Of(seen)),
            Event::Rendered {
                image: Image::Fade(view),
                load: PassLoad::Keep,
                draws: vec![layered(instances, View::Of(seen), unmoved(valid))],
                written: range(),
            },
        ]
    };
    let first_pass = BlurSourceWindow {
        window: SampledWindow {
            offset: [13, 9],
            valid: READ_BOUNDS,
            upsample: None,
        },
        size: [45, 32],
    };
    let expected: Vec<_> = [
        mix(1, 0, Image::Target(0), [0; 4]),
        mix(2, 1, Image::Fade(0), READ_BOUNDS),
        mix(3, 0, Image::Fade(1), READ_BOUNDS),
    ]
    .into_iter()
    .flatten()
    .chain([
        Event::Sampled(View::Of(Image::Fade(0))),
        Event::BlurredInto {
            source: View::Of(Image::Fade(0)),
            window: first_pass,
            slot: ScratchSlot::First,
        },
        Event::Sampled(View::Scratch(0)),
        Event::BlurredInto {
            source: View::Scratch(0),
            window: BlurSourceWindow::written_in([45, 32], &pixels(0..45, 0..32))?,
            slot: ScratchSlot::Second,
        },
        Event::Sampled(View::Scratch(1)),
        Event::Rendered {
            image: Image::Target(0),
            load: PassLoad::Keep,
            draws: vec![layered(
                7..8,
                View::Scratch(1),
                SampledWindow {
                    offset: [13, 9],
                    valid: [0, 0, 45, 32],
                    upsample: None,
                },
            )],
            written: range(),
        },
    ])
    .collect();
    assert_eq!(events, expected);
    Ok(())
}

#[test]
fn a_blur_over_no_pixels_records_no_pass_yet_samples_the_scratch_it_would_write()
-> Result<(), GpuDrawError> {
    let events = walk(working_images(1, 1), &[blurred(pixels(13..13, 9..41))])?;
    assert!(
        !(events.iter()).any(|event| matches!(event, Event::BlurredInto { .. })),
        "{events:?}"
    );
    assert!(
        events.contains(&Event::Sampled(View::Scratch(1))),
        "{events:?}"
    );
    Ok(())
}

#[test]
fn a_filtered_composite_filters_the_source_into_a_view_and_draws_that_view()
-> Result<(), GpuDrawError> {
    let filter = numbered(5..6, blended());
    let steps = [
        cleared_geometry(1, cleared(RED, range()), []),
        composite(Some(filter), numbered(6..7, blended())),
    ];
    let events = walk(working_images(2, 1), &steps)?;
    assert_eq!(
        events,
        [
            Event::Rendered {
                image: Image::Target(1),
                load: PassLoad::ClearRenderArea(cleared(RED, range())),
                draws: Vec::new(),
                written: range(),
            },
            Event::Copied {
                source: Image::Target(1),
                destination: Image::Fade(0),
                range: range(),
                outside: CopyOutside::Discard,
            },
            Event::Sampled(View::Of(Image::Target(1))),
            Event::Rendered {
                image: Image::Fade(0),
                load: PassLoad::Keep,
                draws: vec![layered(
                    5..6,
                    View::Of(Image::Target(1)),
                    unmoved(READ_BOUNDS)
                )],
                written: range(),
            },
            Event::Sampled(View::Of(Image::Fade(0))),
            Event::Rendered {
                image: Image::Target(0),
                load: PassLoad::Keep,
                draws: vec![layered(
                    6..7,
                    View::Of(Image::Fade(0)),
                    unmoved(READ_BOUNDS)
                )],
                written: range(),
            },
        ]
    );
    Ok(())
}

#[test]
fn a_draw_blending_with_its_destination_samples_the_destination_copy() -> Result<(), GpuDrawError> {
    let run = reading_its_destination(numbered(3..4, blended()));
    let events = walk(
        working_images(1, 0),
        &[cleared_geometry(0, cleared(RED, whole()), [run])],
    )?;
    let draws: Vec<_> = (events.iter())
        .filter_map(|event| match event {
            Event::Rendered { draws, .. } => Some(draws.clone()),
            Event::Sampled(_) | Event::Copied { .. } | Event::BlurredInto { .. } => None,
        })
        .flatten()
        .collect();
    assert_eq!(
        draws,
        [Drawn {
            destination: Some(View::Of(Image::Copy)),
            ..drawn(3..4)
        }]
    );
    Ok(())
}

#[test]
fn an_unfaded_backdrop_samples_its_target_directly_without_a_fade_view_or_copy()
-> Result<(), GpuDrawError> {
    let step = backdrop(Vec::new(), numbered(7..8, blended()));
    let events = walk(
        working_images(1, 0),
        &[cleared_geometry(0, cleared(RED, whole()), []), step],
    )?;
    assert!(
        !events
            .iter()
            .any(|event| matches!(event, Event::Copied { .. })),
        "{events:?}"
    );
    assert!(events.contains(&Event::BlurredInto {
        source: View::Of(Image::Target(0)),
        window: BlurSourceWindow {
            window: SampledWindow {
                offset: [13, 9],
                valid: READ_BOUNDS,
                upsample: None,
            },
            size: [45, 32],
        },
        slot: ScratchSlot::First,
    }));
    Ok(())
}

#[test]
fn reading_below_a_layer_without_a_fade_view_fails() {
    let step = backdrop(fades([blended()]), blended());
    let walked = walk(working_images(2, 0), &[step]);
    assert!(matches!(walked, Err(GpuDrawError::ReadWithoutView)));
}

#[test]
fn reading_the_destination_without_a_copy_image_fails() {
    let images = WorkingImages {
        destination_copy: None,
        ..working_images(1, 0)
    };
    let step = cleared_geometry(0, cleared(RED, whole()), [reading()]);
    let walked = walk(images, &[step]);
    assert!(matches!(walked, Err(GpuDrawError::ReadWithoutCopy)));
}

#[test]
fn a_multilevel_blur_folds_its_final_upsample_into_the_sampled_layer_window()
-> Result<(), GpuDrawError> {
    let step = Step::Backdrop {
        target: 0,
        written: range(),
        fades: Vec::new(),
        blur: BlurJob {
            written: range(),
            read: range(),
            levels: 1,
            edge: BlurEdgeMode::Clamp,
            radius: 1,
            kernel_at: 0,
        },
        run: numbered(7..8, blended()),
        following: Vec::new(),
    };
    let events = walk(
        working_images(1, 0),
        &[cleared_geometry(0, cleared(RED, whole()), []), step],
    )?;
    let blur_passes = (events.iter())
        .filter(|event| matches!(event, Event::BlurredInto { .. }))
        .count();
    assert_eq!(blur_passes, 3);
    assert!(events.contains(&Event::Rendered {
        image: Image::Target(0),
        load: PassLoad::Keep,
        draws: vec![layered(
            7..8,
            View::Scratch(0),
            SampledWindow {
                offset: [13, 9],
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
    assert_eq!(blur_passes, 3);
    assert!(events.contains(&Event::Rendered {
        image: Image::Target(0),
        load: PassLoad::Keep,
        draws: vec![layered(
            6..7,
            View::Scratch(0),
            SampledWindow {
                offset: [5, 3],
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
            View::Scratch(0),
            SampledWindow {
                offset: [13, 9],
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
                valid: READ_BOUNDS,
                upsample: None,
            },
        )],
        written: range(),
    }));
    Ok(())
}

mod backdrop_folding;
