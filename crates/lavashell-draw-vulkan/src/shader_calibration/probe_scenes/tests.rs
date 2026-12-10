// SPDX-License-Identifier: GPL-3.0-only
use super::*;

#[derive(Debug, thiserror::Error)]
enum FittingTestFailure {
    #[error(transparent)]
    Range(#[from] TryFromIntError),
    #[error("no probe size fits a budget of {0:?}: {1:?}")]
    NotFitted(Duration, ProbeFit),
}

fn fit_size(
    budget: Duration,
    frame_budget: Duration,
    time: PredictedProbeTime,
) -> Result<ProbeSize, FittingTestFailure> {
    match ProbeSize::within(budget, frame_budget, time)? {
        ProbeFit::Size(size) => Ok(size),
        other => Err(FittingTestFailure::NotFitted(budget, other)),
    }
}

fn predicted(size: ProbeSize, time: PredictedProbeTime) -> u128 {
    let warming = u128::from(ProbeSize::WARMING.class_pixels());
    time.classes_at_warming.as_nanos() * u128::from(size.class_pixels()) / warming
        + time.staircases_per_layer.as_nanos() * u128::from(size.layers)
}

fn predicted_class_frame(size: ProbeSize, slowest_class: Duration) -> u128 {
    let warming = u128::from(ProbeSize::WARMING.class_pixels());
    slowest_class.as_nanos() * u128::from(size.class_pixels()) / warming
}

#[test]
fn staircases_that_take_the_whole_budget_leave_no_size_to_measure_at() -> Result<(), TryFromIntError>
{
    let budget = Duration::from_millis(500);
    let frame_budget = budget;
    let fitted = ProbeSize::within(
        budget,
        frame_budget,
        PredictedProbeTime {
            classes_at_warming: Duration::from_millis(1),
            staircases_per_layer: Duration::from_millis(500),
            slowest_class_at_warming: Duration::from_micros(50),
            slowest_staircase_per_layer: Duration::from_millis(10),
        },
    )?;
    assert_eq!(fitted, ProbeFit::StaircasesExceedBudget);
    Ok(())
}

#[test]
fn slow_classes_shrink_one_layer_until_the_rounds_fit_the_budget() -> Result<(), FittingTestFailure>
{
    let budget = Duration::from_millis(900);
    let frame_budget = budget;
    let time = PredictedProbeTime {
        classes_at_warming: Duration::from_millis(2000),
        staircases_per_layer: Duration::from_millis(300),
        slowest_class_at_warming: Duration::from_millis(20),
        slowest_staircase_per_layer: Duration::from_millis(10),
    };
    let size = fit_size(budget, frame_budget, time)?;
    assert_eq!(size.layers, 1);
    assert!(size.class_side < ProbeSize::WARMING.class_side);
    assert!(predicted(size, time) <= budget.as_nanos());
    let one_more = ProbeSize {
        class_side: size.class_side + 1,
        ..size
    };
    assert!(predicted(one_more, time) > budget.as_nanos());
    Ok(())
}

#[test]
fn fast_classes_stack_layers_whose_staircases_still_fit_the_budget()
-> Result<(), FittingTestFailure> {
    let budget = Duration::from_millis(900);
    let frame_budget = budget;
    let time = PredictedProbeTime {
        classes_at_warming: Duration::from_micros(10),
        staircases_per_layer: Duration::from_millis(20),
        slowest_class_at_warming: Duration::from_micros(1),
        slowest_staircase_per_layer: Duration::from_millis(3),
    };
    let size = fit_size(budget, frame_budget, time)?;
    assert_eq!(size.class_side, PROBE_SIDE);
    assert!(size.layers > 1);
    assert!(predicted(size, time) <= budget.as_nanos());
    let one_more = ProbeSize {
        layers: size.layers + 1,
        ..size
    };
    assert!(predicted(one_more, time) > budget.as_nanos());
    Ok(())
}

#[test]
fn classes_and_staircases_predicted_to_take_no_time_cap_at_the_largest_probe_size()
-> Result<(), FittingTestFailure> {
    let budget = Duration::from_millis(900);
    let frame_budget = Duration::from_millis(5);
    let free = PredictedProbeTime {
        classes_at_warming: Duration::ZERO,
        staircases_per_layer: Duration::ZERO,
        slowest_class_at_warming: Duration::ZERO,
        slowest_staircase_per_layer: Duration::ZERO,
    };
    let size = fit_size(budget, frame_budget, free)?;
    assert_eq!(size, ProbeSize::LARGEST);
    assert_eq!(size.class_side, PROBE_SIDE);
    assert_eq!(size.layers, ProbeSize::LARGEST.layers);
    assert_eq!(size.class_pixels(), ProbeSize::LARGEST.class_pixels());
    Ok(())
}

#[test]
fn classes_predicted_far_below_any_real_draw_time_cap_at_the_largest_probe_size()
-> Result<(), FittingTestFailure> {
    let budget = Duration::from_millis(900);
    let frame_budget = Duration::from_millis(5);
    let time = PredictedProbeTime {
        classes_at_warming: Duration::from_nanos(1),
        staircases_per_layer: Duration::from_nanos(1),
        slowest_class_at_warming: Duration::from_nanos(1),
        slowest_staircase_per_layer: Duration::from_nanos(1),
    };
    let size = fit_size(budget, frame_budget, time)?;
    assert_eq!(size, ProbeSize::LARGEST);
    assert_eq!(size.class_side, PROBE_SIDE);
    assert_eq!(size.layers, ProbeSize::LARGEST.layers);
    assert_eq!(size.class_pixels(), ProbeSize::LARGEST.class_pixels());
    Ok(())
}

#[test]
fn free_classes_stack_as_many_layers_as_the_staircases_leave_room_for()
-> Result<(), FittingTestFailure> {
    let budget = Duration::from_millis(900);
    let frame_budget = budget;
    let time = PredictedProbeTime {
        classes_at_warming: Duration::ZERO,
        staircases_per_layer: Duration::from_millis(100),
        slowest_class_at_warming: Duration::ZERO,
        slowest_staircase_per_layer: Duration::from_millis(3),
    };
    let size = fit_size(budget, frame_budget, time)?;
    assert_eq!(size.class_side, PROBE_SIDE);
    assert_eq!(size.layers, 9);
    Ok(())
}

#[test]
fn a_single_slow_class_caps_the_probe_size_within_the_frame_budget()
-> Result<(), FittingTestFailure> {
    let budget = Duration::from_millis(900);
    let frame_budget = Duration::from_millis(5);
    let slowest_class = Duration::from_millis(4);
    let time = PredictedProbeTime {
        classes_at_warming: Duration::from_millis(16),
        staircases_per_layer: Duration::from_millis(10),
        slowest_class_at_warming: slowest_class,
        slowest_staircase_per_layer: Duration::from_millis(1),
    };
    let size = fit_size(budget, frame_budget, time)?;
    assert_eq!(size.layers, 1);
    assert!(size.class_side < PROBE_SIDE);
    assert!(predicted_class_frame(size, slowest_class) <= frame_budget.as_nanos());
    let one_wider = ProbeSize {
        class_side: size.class_side + 1,
        ..size
    };
    assert!(predicted_class_frame(one_wider, slowest_class) > frame_budget.as_nanos());
    Ok(())
}

#[test]
fn a_single_class_too_slow_for_the_smallest_side_leaves_no_size_to_measure_at()
-> Result<(), TryFromIntError> {
    let budget = Duration::from_millis(900);
    let frame_budget = Duration::from_millis(5);
    let fitted = ProbeSize::within(
        budget,
        frame_budget,
        PredictedProbeTime {
            classes_at_warming: Duration::from_millis(85),
            staircases_per_layer: Duration::from_millis(10),
            slowest_class_at_warming: Duration::from_millis(85),
            slowest_staircase_per_layer: Duration::from_millis(1),
        },
    )?;
    assert_eq!(fitted, ProbeFit::SingleFrameExceedsBudget);
    Ok(())
}

#[test]
fn a_single_slow_staircase_caps_the_layer_count_within_the_frame_budget()
-> Result<(), FittingTestFailure> {
    let budget = Duration::from_millis(900);
    let frame_budget = Duration::from_millis(5);
    let slowest_staircase = Duration::from_millis(2);
    let time = PredictedProbeTime {
        classes_at_warming: Duration::from_micros(10),
        staircases_per_layer: Duration::from_millis(20),
        slowest_class_at_warming: Duration::from_micros(1),
        slowest_staircase_per_layer: slowest_staircase,
    };
    let size = fit_size(budget, frame_budget, time)?;
    assert_eq!(size.class_side, PROBE_SIDE);
    assert_eq!(size.layers, 2);
    assert!(slowest_staircase * size.layers <= frame_budget);
    assert!(slowest_staircase * (size.layers + 1) > frame_budget);
    Ok(())
}

#[test]
fn a_single_staircase_slower_than_the_frame_budget_leaves_no_size_to_measure_at()
-> Result<(), TryFromIntError> {
    let budget = Duration::from_millis(900);
    let frame_budget = Duration::from_millis(5);
    let fitted = ProbeSize::within(
        budget,
        frame_budget,
        PredictedProbeTime {
            classes_at_warming: Duration::from_micros(10),
            staircases_per_layer: Duration::from_millis(20),
            slowest_class_at_warming: Duration::from_micros(1),
            slowest_staircase_per_layer: Duration::from_millis(6),
        },
    )?;
    assert_eq!(fitted, ProbeFit::SingleFrameExceedsBudget);
    Ok(())
}

#[test]
fn classes_too_slow_for_the_total_budget_at_the_smallest_side_do_not_clamp_up()
-> Result<(), TryFromIntError> {
    let budget = Duration::from_millis(900);
    let frame_budget = Duration::from_millis(900);
    let fitted = ProbeSize::within(
        budget,
        frame_budget,
        PredictedProbeTime {
            classes_at_warming: Duration::from_secs(20),
            staircases_per_layer: Duration::from_millis(10),
            slowest_class_at_warming: Duration::from_millis(5),
            slowest_staircase_per_layer: Duration::from_millis(1),
        },
    )?;
    assert_eq!(fitted, ProbeFit::ClassesExceedBudget);
    Ok(())
}
