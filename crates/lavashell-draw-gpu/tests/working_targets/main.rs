// SPDX-License-Identifier: GPL-3.0-only
#![forbid(unsafe_code)]

use lavashell_draw::{BlurEdgeMode, PixelRange};
use lavashell_draw_gpu::{
    BackdropBatch, BackdropDraw, BlurJob, GeometryRun, Step, WorkingTargetSource, WorkingTargets,
};
use lavashell_test_draw_gpu::StandInSampling;
use lavashell_test_draw_gpu::steps::{
    backdrop, blended, fades, geometry, range, reading, reading_its_destination,
};
use std::cell::Cell;
use std::convert::Infallible;

type TestStep = Step<StandInSampling>;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum MadeTarget {
    Working(usize),
    DestinationCopy(usize),
}

#[derive(Default)]
struct CountingSource {
    working: Cell<usize>,
    copies: Cell<usize>,
}

fn count_next(made: &Cell<usize>) -> usize {
    let count = made.get();
    made.set(count + 1);
    count
}

impl WorkingTargetSource for CountingSource {
    type Target = MadeTarget;
    type Scratch = [u32; 2];
    type Error = Infallible;

    fn create_working(&self) -> Result<MadeTarget, Infallible> {
        Ok(MadeTarget::Working(count_next(&self.working)))
    }

    fn create_destination_copy(&self) -> Result<MadeTarget, Infallible> {
        Ok(MadeTarget::DestinationCopy(count_next(&self.copies)))
    }

    fn create_scratch(&self, size: [u32; 2]) -> Result<[u32; 2], Infallible> {
        Ok(size)
    }
}

type TestTargets = WorkingTargets<MadeTarget, [u32; 2]>;

fn prepared(
    targets: &mut TestTargets,
    source: &CountingSource,
    offscreen_targets: usize,
    steps: &[TestStep],
) -> Result<(), Infallible> {
    targets.prepare(source, offscreen_targets, steps)
}

fn with_fades(count: usize) -> Vec<TestStep> {
    let mixes = std::iter::repeat_n(blended::<StandInSampling>(), count);
    vec![backdrop(fades(mixes), blended())]
}

fn blurring_columns_and_rows(columns: u32, rows: u32) -> TestStep {
    let read = PixelRange {
        columns: 0..columns,
        rows: 0..rows,
    };
    Step::Backdrop {
        target: 0,
        fades: Vec::new(),
        blurs: BackdropBatch::one(BackdropDraw {
            written: range(),
            blur: BlurJob {
                written: read.clone(),
                read,
                four_x_levels: 0,
                two_x_levels: 0,
                edge: BlurEdgeMode::Clamp,
                radius: 1,
                kernel_at: 0,
            },
            runs: vec![blended()],
        }),
        following: Vec::new(),
    }
}

#[test]
fn offscreen_targets_are_kept_added_and_dropped_to_the_requested_count() -> Result<(), Infallible> {
    let source = CountingSource::default();
    let mut targets = TestTargets::new([64, 48]);
    prepared(&mut targets, &source, 2, &[])?;
    assert_eq!(
        targets.offscreen(),
        [MadeTarget::Working(0), MadeTarget::Working(1)]
    );
    prepared(&mut targets, &source, 3, &[])?;
    assert_eq!(
        targets.offscreen(),
        [
            MadeTarget::Working(0),
            MadeTarget::Working(1),
            MadeTarget::Working(2)
        ]
    );
    prepared(&mut targets, &source, 1, &[])?;
    assert_eq!(targets.offscreen(), [MadeTarget::Working(0)]);
    Ok(())
}

#[test]
fn a_frame_holds_one_fade_view_per_fade_up_to_the_two_that_alternate() -> Result<(), Infallible> {
    let source = CountingSource::default();
    let mut targets = TestTargets::new([64, 48]);
    let held_views = |targets: &TestTargets| targets.fade_views().len();
    prepared(&mut targets, &source, 0, &[])?;
    assert_eq!(held_views(&targets), 0);
    prepared(&mut targets, &source, 0, &with_fades(0))?;
    assert_eq!(held_views(&targets), 0);
    prepared(&mut targets, &source, 0, &with_fades(1))?;
    assert_eq!(held_views(&targets), 1);
    prepared(&mut targets, &source, 0, &with_fades(2))?;
    assert_eq!(held_views(&targets), 2);
    prepared(&mut targets, &source, 0, &with_fades(5))?;
    assert_eq!(held_views(&targets), 2);
    Ok(())
}

#[test]
fn a_destination_copy_is_held_only_while_a_step_reads_its_destination() -> Result<(), Infallible> {
    let source = CountingSource::default();
    let mut targets = TestTargets::new([64, 48]);
    let reading_steps = [geometry([GeometryRun::Draw(reading())])];
    prepared(
        &mut targets,
        &source,
        0,
        &[geometry([GeometryRun::Draw(blended())])],
    )?;
    assert_eq!(targets.copy(), None);
    prepared(&mut targets, &source, 0, &reading_steps)?;
    assert_eq!(targets.copy(), Some(&MadeTarget::DestinationCopy(0)));
    let backdrop_reading = [backdrop(Vec::new(), reading_its_destination(blended()))];
    prepared(&mut targets, &source, 0, &backdrop_reading)?;
    assert_eq!(targets.copy(), Some(&MadeTarget::DestinationCopy(0)));
    prepared(&mut targets, &source, 0, &[])?;
    assert_eq!(targets.copy(), None);
    prepared(&mut targets, &source, 0, &reading_steps)?;
    assert_eq!(targets.copy(), Some(&MadeTarget::DestinationCopy(1)));
    Ok(())
}

#[test]
fn a_frame_without_blurs_makes_no_scratch() -> Result<(), Infallible> {
    let mut targets = TestTargets::new([64, 48]);
    prepared(
        &mut targets,
        &CountingSource::default(),
        0,
        &[geometry([GeometryRun::Draw(blended())])],
    )?;
    assert_eq!(targets.scratch(), None);
    Ok(())
}

#[test]
fn scratch_grows_each_side_to_a_power_of_two_within_the_surface() -> Result<(), Infallible> {
    let source = CountingSource::default();
    let blurring = [blurring_columns_and_rows(45, 32)];
    let mut large = TestTargets::new([100, 100]);
    prepared(&mut large, &source, 0, &blurring)?;
    assert_eq!(large.scratch(), Some(&[[64, 32], [64, 32]]));
    let mut narrow = TestTargets::new([50, 40]);
    prepared(&mut narrow, &source, 0, &blurring)?;
    assert_eq!(narrow.scratch(), Some(&[[50, 32], [50, 32]]));
    Ok(())
}

#[test]
fn scratch_holding_every_blurred_read_is_kept_and_grown_scratch_keeps_its_larger_side()
-> Result<(), Infallible> {
    let source = CountingSource::default();
    let mut targets = TestTargets::new([100, 100]);
    prepared(
        &mut targets,
        &source,
        0,
        &[blurring_columns_and_rows(16, 64)],
    )?;
    assert_eq!(targets.scratch(), Some(&[[16, 64], [16, 64]]));
    prepared(
        &mut targets,
        &source,
        0,
        &[blurring_columns_and_rows(10, 10)],
    )?;
    assert_eq!(targets.scratch(), Some(&[[16, 64], [16, 64]]));
    prepared(
        &mut targets,
        &source,
        0,
        &[blurring_columns_and_rows(45, 32)],
    )?;
    assert_eq!(targets.scratch(), Some(&[[64, 64], [64, 64]]));
    Ok(())
}

#[test]
fn batched_multilevel_backdrops_size_scratch_from_their_packed_half_scale_envelope()
-> Result<(), Infallible> {
    let source = CountingSource::default();
    let mut targets = TestTargets::new([1440, 3120]);
    let header = PixelRange {
        columns: 0..1440,
        rows: 0..413,
    };
    let dock = PixelRange {
        columns: 42..1398,
        rows: 2714..3078,
    };
    let batched = Step::Backdrop {
        target: 0,
        fades: Vec::new(),
        blurs: BackdropBatch {
            first: BackdropDraw {
                written: header.clone(),
                blur: BlurJob {
                    read: header.clone(),
                    written: header,
                    four_x_levels: 0,
                    two_x_levels: 5,
                    edge: BlurEdgeMode::Clamp,
                    radius: 2,
                    kernel_at: 0,
                },
                runs: vec![blended()],
            },
            more: vec![BackdropDraw {
                written: dock.clone(),
                blur: BlurJob {
                    read: dock.clone(),
                    written: dock,
                    four_x_levels: 0,
                    two_x_levels: 5,
                    edge: BlurEdgeMode::Clamp,
                    radius: 2,
                    kernel_at: 0,
                },
                runs: vec![blended()],
            }],
        },
        following: Vec::new(),
    };
    prepared(&mut targets, &source, 0, &[batched])?;
    assert_eq!(targets.scratch(), Some(&[[1024, 512], [1024, 512]]));
    Ok(())
}
