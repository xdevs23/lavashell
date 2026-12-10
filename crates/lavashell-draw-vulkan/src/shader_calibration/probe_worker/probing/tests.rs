// SPDX-License-Identifier: GPL-3.0-only
use super::*;
use crate::shader_calibration::probe_scenes::{PROBE_SIDE, SMALLEST_CLASS_SIDE};

const STAIRCASE_LAYER: Duration = Duration::from_millis(1);

#[derive(Debug, thiserror::Error)]
enum ProbingTestFailure {
    #[error(transparent)]
    Probe(#[from] ProbeFailure),
    #[error("the schedule ended without a cost table")]
    NoTable,
    #[error("the cost table has no entry for {0:?}")]
    MissingEntry(MenuGroup),
}

fn split_once_full_twice_as_long(frame: ProbeFrame, size: ProbeSize) -> Duration {
    let split = Duration::from_nanos(size.class_pixels());
    let alternating = STAIRCASE_LAYER * size.layers;
    match (frame.pair, frame.side) {
        (ProbePair::Drawing { .. }, Side::Split) => split,
        (ProbePair::Drawing { .. }, Side::Full) => split * 2,
        (ProbePair::Switching { .. }, Side::Split) => alternating * 2,
        (ProbePair::Switching { .. }, Side::Full) => alternating,
    }
}

fn fed(
    probing: &mut Probing,
    drawn_in: impl Fn(ProbeFrame, ProbeSize) -> Duration,
) -> Result<CostTable, ProbingTestFailure> {
    while let Some(frame) = probing.next_frame() {
        if let Some(table) = probing.record(drawn_in(frame, probing.size()), Duration::ZERO)? {
            return Ok(table);
        }
    }
    Err(ProbingTestFailure::NoTable)
}

fn warm_up_and_frame_budget(
    probing: &mut Probing,
    drawn_in: impl Fn(ProbeFrame, ProbeSize) -> Duration,
) -> Result<Duration, ProbingTestFailure> {
    while probing.size() == ProbeSize::WARMING {
        let Some(frame) = probing.next_frame() else {
            return Err(ProbingTestFailure::NoTable);
        };
        let table = probing.record(drawn_in(frame, probing.size()), Duration::ZERO)?;
        assert!(table.is_none());
    }
    let left = GPU_BUDGET
        .checked_sub(probing.gpu_spent)
        .ok_or(ProbeFailure::GpuBudget {
            spent: probing.gpu_spent,
        })?;
    let frames_per_round =
        u32::try_from(Probing::frames_per_round()).map_err(ProbeFailure::from)?;
    Ok(left / frames_per_round)
}

#[test]
fn probing_fed_times_within_its_budget_prices_each_group_on_every_class_it_serves_at_its_split_time_and_every_switch()
-> Result<(), ProbingTestFailure> {
    let mut probing = Probing::new();
    let table = fed(&mut probing, split_once_full_twice_as_long)?;
    let split = Duration::from_nanos(probing.size().class_pixels());
    for pair in ProbePair::every() {
        match pair {
            ProbePair::Drawing {
                group: MenuGroup::Full,
                class,
            } => assert_eq!(table.drawing_of(MenuGroup::Full, class), Some(split * 2)),
            ProbePair::Drawing { group, class } => {
                assert_eq!(table.drawing_of(group, class), Some(split), "{pair:?}");
                assert_eq!(table.drawing_of(MenuGroup::Full, class), Some(split * 2));
            }
            ProbePair::Switching { group } => {
                assert!(table.switching_of(group).is_some(), "{pair:?}");
            }
        }
    }
    Ok(())
}

#[test]
fn a_measured_frame_that_overruns_the_gpu_budget_before_the_first_round_ends_stops_the_probing() {
    let mut probing = Probing::new();
    let fed = fed(&mut probing, |frame, size| match size {
        ProbeSize::WARMING => split_once_full_twice_as_long(frame, size),
        ProbeSize { .. } => GPU_BUDGET,
    });
    assert!(
        matches!(fed, Err(ProbingTestFailure::Probe(ProbeFailure::GpuBudget { spent })) if spent > GPU_BUDGET),
        "{fed:?}"
    );
}

#[test]
fn a_warm_up_frame_beyond_one_round_budget_stops_the_probing() {
    let mut probing = Probing::new();
    let over = GPU_BUDGET / MEASURED_ROUNDS + Duration::from_millis(1);
    let recorded = probing.record(over, Duration::ZERO);
    assert!(
        matches!(recorded, Err(ProbeFailure::FrameBeyondRoundBudget { spent }) if spent == over),
        "{recorded:?}"
    );
    assert!(probing.next < warm_up().len());
}

#[test]
fn warm_up_frames_that_overrun_the_gpu_budget_stop_before_warm_up_ends() {
    let mut probing = Probing::new();
    let chunk = GPU_BUDGET / 5;
    let fed = fed(&mut probing, |_, _| chunk);
    assert!(
        matches!(fed, Err(ProbingTestFailure::Probe(ProbeFailure::GpuBudget { spent })) if spent > GPU_BUDGET),
        "{fed:?}"
    );
    assert_eq!(probing.size(), ProbeSize::WARMING);
    assert!(probing.next < warm_up().len());
}

#[test]
fn a_measured_frame_beyond_one_round_budget_stops_the_probing() {
    let mut probing = Probing::new();
    let over = GPU_BUDGET / MEASURED_ROUNDS + Duration::from_millis(1);
    let fed = fed(&mut probing, |frame, size| match size {
        ProbeSize::WARMING => split_once_full_twice_as_long(frame, size),
        ProbeSize { .. } => over,
    });
    assert!(
        matches!(fed, Err(ProbingTestFailure::Probe(ProbeFailure::FrameBeyondRoundBudget { spent })) if spent == over),
        "{fed:?}"
    );
    assert_ne!(probing.size(), ProbeSize::WARMING);
}

#[test]
fn a_compile_budget_overrun_is_not_masked_by_a_slow_frame_or_gpu_budget() {
    let mut probing = Probing::new();
    let recorded = probing.record(GPU_BUDGET * 2, COMPILE_BUDGET + Duration::from_millis(1));
    assert!(
        matches!(recorded, Err(ProbeFailure::CompileBudget { .. })),
        "{recorded:?}"
    );
}

#[test]
fn a_single_slow_class_during_warm_up_bounds_the_measured_probe_size()
-> Result<(), ProbingTestFailure> {
    let mut probing = Probing::new();
    let slow_warming_ns = 4_000_000u64;
    let time_of = |frame: ProbeFrame, size: ProbeSize| match frame.pair {
        ProbePair::Drawing {
            class: MenuGroup::Full,
            ..
        } => Duration::from_nanos(
            slow_warming_ns * size.class_pixels() / ProbeSize::WARMING.class_pixels(),
        ),
        ProbePair::Drawing { .. } => Duration::from_micros(10),
        ProbePair::Switching { .. } => Duration::from_micros(10) * size.layers,
    };
    let frame_budget = warm_up_and_frame_budget(&mut probing, time_of)?;
    let table = fed(&mut probing, time_of)?;
    let size = probing.size();
    assert_eq!(size.layers, 1);
    assert!(size.class_side < PROBE_SIDE);
    let full_time = table
        .drawing_of(MenuGroup::Full, MenuGroup::Full)
        .ok_or(ProbingTestFailure::MissingEntry(MenuGroup::Full))?;
    assert!(full_time <= frame_budget);
    let one_wider = ProbeSize {
        class_side: size.class_side + 1,
        ..size
    };
    let wider_time = Duration::from_nanos(
        slow_warming_ns * one_wider.class_pixels() / ProbeSize::WARMING.class_pixels(),
    );
    assert!(wider_time > frame_budget);
    Ok(())
}

#[test]
fn a_single_slow_staircase_during_warm_up_bounds_the_measured_layers()
-> Result<(), ProbingTestFailure> {
    let mut probing = Probing::new();
    let slow_staircase = Duration::from_millis(2);
    let time_of = |frame: ProbeFrame, size: ProbeSize| match (frame.pair, frame.side) {
        (
            ProbePair::Switching {
                group: MenuGroup::Rects,
            },
            Side::Split,
        ) => slow_staircase * size.layers,
        (
            ProbePair::Switching {
                group: MenuGroup::Rects,
            },
            Side::Full,
        ) => (slow_staircase / 2) * size.layers,
        (ProbePair::Switching { .. }, _) => Duration::from_micros(10) * size.layers,
        (ProbePair::Drawing { .. }, _) => Duration::from_micros(10),
    };
    let frame_budget = warm_up_and_frame_budget(&mut probing, time_of)?;
    let table = fed(&mut probing, time_of)?;
    let switching = table
        .switching_of(MenuGroup::Rects)
        .ok_or(ProbingTestFailure::MissingEntry(MenuGroup::Rects))?;
    assert!(switching > Duration::ZERO);
    let size = probing.size();
    assert_eq!(size.class_side, PROBE_SIDE);
    assert_eq!(size.layers, 2);
    assert!(slow_staircase * size.layers <= frame_budget);
    assert!(slow_staircase * (size.layers + 1) > frame_budget);
    Ok(())
}

#[test]
fn a_single_staircase_slower_than_the_frame_budget_during_warm_up_stops_the_probing() {
    let mut probing = Probing::new();
    let staircase = Duration::from_millis(10);
    let other = Duration::from_micros(1);
    let fed = fed(&mut probing, |frame, size| match frame.pair {
        ProbePair::Switching {
            group: MenuGroup::Rects,
        } => staircase * size.layers,
        ProbePair::Switching { .. } => other * size.layers,
        ProbePair::Drawing { .. } => other,
    });
    assert!(
        matches!(
            fed,
            Err(ProbingTestFailure::Probe(ProbeFailure::FrameBeyondBudget {
                slowest_staircase,
                frame_budget,
                ..
            })) if slowest_staircase == staircase && slowest_staircase > frame_budget
        ),
        "{fed:?}"
    );
    assert_eq!(probing.size(), ProbeSize::WARMING);
}

#[test]
fn a_single_class_too_slow_for_the_smallest_side_during_warm_up_stops_the_probing()
-> Result<(), ProbingTestFailure> {
    let mut probing = Probing::new();
    let slow_class_ns = 100_000_000u64;
    let slow_class = Duration::from_nanos(slow_class_ns);
    let other = Duration::from_micros(1);
    let fed = fed(&mut probing, |frame, size| match frame.pair {
        ProbePair::Drawing {
            class: MenuGroup::Full,
            ..
        } => Duration::from_nanos(
            slow_class_ns * size.class_pixels() / ProbeSize::WARMING.class_pixels(),
        ),
        ProbePair::Drawing { .. } => other,
        ProbePair::Switching { .. } => other * size.layers,
    });
    let smallest_to_warming = u32::try_from(
        ProbeSize::WARMING.class_pixels()
            / (u64::from(SMALLEST_CLASS_SIDE) * u64::from(SMALLEST_CLASS_SIDE)),
    )
    .map_err(ProbeFailure::from)?;
    assert!(
        matches!(
            fed,
            Err(ProbingTestFailure::Probe(ProbeFailure::FrameBeyondBudget {
                slowest_class,
                frame_budget,
                ..
            })) if slowest_class == slow_class && frame_budget < slow_class / smallest_to_warming
        ),
        "{fed:?}"
    );
    assert_eq!(probing.size(), ProbeSize::WARMING);
    Ok(())
}

#[test]
fn a_warm_up_that_hits_the_total_budget_for_three_rounds_at_the_smallest_side_falls_back_to_one_round()
-> Result<(), ProbingTestFailure> {
    let mut probing = Probing::new();
    let class_at_warming_ns = 13_000_000u64;
    let switching = Duration::from_micros(10);
    let table = fed(&mut probing, |frame, size| match frame.pair {
        ProbePair::Drawing { .. } => Duration::from_nanos(
            class_at_warming_ns * size.class_pixels() / ProbeSize::WARMING.class_pixels(),
        ),
        ProbePair::Switching { .. } => switching * size.layers,
    })?;
    assert!(
        table
            .drawing_of(MenuGroup::Full, MenuGroup::Full)
            .ok_or(ProbingTestFailure::MissingEntry(MenuGroup::Full))?
            > Duration::ZERO
    );
    assert_eq!(probing.size().layers, 1);
    assert_eq!(probing.completed_rounds(), 1);
    Ok(())
}

#[test]
fn a_warm_up_that_leaves_less_budget_than_one_round_of_staircases_takes_stops_the_probing() {
    let mut probing = Probing::new();
    let staircase = GPU_BUDGET / 24;
    let fed = fed(&mut probing, |frame, _| match frame.pair {
        ProbePair::Drawing { .. } => Duration::from_micros(1),
        ProbePair::Switching { .. } => staircase,
    });
    let one_round: Duration = round()
        .filter(|frame| matches!(frame.pair, ProbePair::Switching { .. }))
        .map(|_| staircase)
        .sum();
    assert!(
        matches!(fed, Err(ProbingTestFailure::Probe(ProbeFailure::RoundBeyondBudget { staircases, .. })) if staircases == one_round),
        "{fed:?}"
    );
    assert_eq!(probing.size(), ProbeSize::WARMING);
}

#[test]
fn pipelines_that_took_longer_to_build_than_the_compile_budget_stop_the_probing() {
    let mut probing = Probing::new();
    let recorded = probing.record(
        Duration::from_micros(1),
        COMPILE_BUDGET + Duration::from_millis(1),
    );
    assert!(
        matches!(recorded, Err(ProbeFailure::CompileBudget { .. })),
        "{recorded:?}"
    );
}

#[test]
fn a_round_holds_thirty_two_drawing_pairs_and_ten_switching_pairs_each_drawn_split_full_full_split()
{
    let pairs: Vec<_> = ProbePair::every().collect();
    let drawing = (pairs.iter())
        .filter(|pair| matches!(pair, ProbePair::Drawing { .. }))
        .count();
    assert_eq!(
        (drawing, pairs.len() - drawing),
        (1 + 2 + 2 + 2 + 4 + 4 + 3 + 3 + 4 + 6 + 1, 10)
    );
    let sides: Vec<_> = round().take(4).map(|frame| frame.side).collect();
    assert_eq!(sides, [Side::Split, Side::Full, Side::Full, Side::Split]);
    assert_eq!(round().count(), 4 * pairs.len());
}

#[test]
fn a_warm_up_frame_reported_to_take_no_time_stops_the_probing() {
    let mut probing = Probing::new();
    let recorded = probing.record(Duration::ZERO, Duration::ZERO);
    assert!(
        matches!(recorded, Err(ProbeFailure::ZeroFrameTime)),
        "{recorded:?}"
    );
    assert_eq!(probing.next, 0);
    assert!(probing.samples.is_empty());
    assert_eq!(probing.gpu_spent, Duration::ZERO);
}

#[test]
fn a_measured_frame_reported_to_take_no_time_stops_the_probing() {
    let mut probing = Probing::new();
    let fed = fed(&mut probing, |frame, size| match size {
        ProbeSize::WARMING => split_once_full_twice_as_long(frame, size),
        ProbeSize { .. } => Duration::ZERO,
    });
    assert!(
        matches!(
            fed,
            Err(ProbingTestFailure::Probe(ProbeFailure::ZeroFrameTime))
        ),
        "{fed:?}"
    );
    assert_ne!(probing.size(), ProbeSize::WARMING);
}
