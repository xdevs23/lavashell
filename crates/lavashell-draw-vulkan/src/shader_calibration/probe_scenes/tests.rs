// SPDX-License-Identifier: GPL-3.0-only
use super::*;

#[derive(Debug, thiserror::Error)]
enum FittingTestFailure {
    #[error(transparent)]
    Range(#[from] TryFromIntError),
    #[error("no probe size fits a budget of {0:?}")]
    NoSize(Duration),
}

fn predicted(size: ProbeSize, time: PredictedProbeTime) -> u128 {
    let warming = u128::from(ProbeSize::WARMING.class_pixels());
    time.classes_at_warming.as_nanos() * u128::from(size.class_pixels()) / warming
        + time.staircases_per_layer.as_nanos() * u128::from(size.layers)
}

#[test]
fn staircases_that_take_the_whole_budget_leave_no_size_to_measure_at() -> Result<(), TryFromIntError>
{
    let fitted = ProbeSize::within(
        Duration::from_millis(500),
        PredictedProbeTime {
            classes_at_warming: Duration::from_millis(1),
            staircases_per_layer: Duration::from_millis(500),
        },
    )?;
    assert_eq!(fitted, None);
    Ok(())
}

#[test]
fn slow_classes_shrink_one_layer_until_the_rounds_fit_the_budget() -> Result<(), FittingTestFailure>
{
    let budget = Duration::from_millis(900);
    let time = PredictedProbeTime {
        classes_at_warming: Duration::from_millis(2000),
        staircases_per_layer: Duration::from_millis(300),
    };
    let size = ProbeSize::within(budget, time)?.ok_or(FittingTestFailure::NoSize(budget))?;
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
    let time = PredictedProbeTime {
        classes_at_warming: Duration::from_micros(10),
        staircases_per_layer: Duration::from_millis(20),
    };
    let size = ProbeSize::within(budget, time)?.ok_or(FittingTestFailure::NoSize(budget))?;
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
fn classes_and_staircases_predicted_to_take_no_time_measure_at_most_the_pixels_of_the_largest_framebuffer()
-> Result<(), FittingTestFailure> {
    let budget = Duration::from_millis(900);
    let free = PredictedProbeTime {
        classes_at_warming: Duration::ZERO,
        staircases_per_layer: Duration::ZERO,
    };
    let size = ProbeSize::within(budget, free)?.ok_or(FittingTestFailure::NoSize(budget))?;
    let largest_framebuffer = u64::from(LARGEST_FRAMEBUFFER_PX) * u64::from(LARGEST_FRAMEBUFFER_PX);
    assert_eq!(size.class_side, PROBE_SIDE);
    assert_eq!(size.class_pixels(), largest_framebuffer);
    Ok(())
}

#[test]
fn classes_predicted_far_below_any_real_draw_time_stack_no_more_layers_than_the_largest_framebuffer_holds()
-> Result<(), FittingTestFailure> {
    let budget = Duration::from_millis(900);
    let time = PredictedProbeTime {
        classes_at_warming: Duration::from_nanos(1),
        staircases_per_layer: Duration::from_nanos(1),
    };
    let size = ProbeSize::within(budget, time)?.ok_or(FittingTestFailure::NoSize(budget))?;
    let largest_framebuffer = u64::from(LARGEST_FRAMEBUFFER_PX) * u64::from(LARGEST_FRAMEBUFFER_PX);
    assert_eq!(size.class_side, PROBE_SIDE);
    assert_eq!(size.class_pixels(), largest_framebuffer);
    Ok(())
}

#[test]
fn free_classes_stack_as_many_layers_as_the_staircases_leave_room_for()
-> Result<(), FittingTestFailure> {
    let budget = Duration::from_millis(900);
    let time = PredictedProbeTime {
        classes_at_warming: Duration::ZERO,
        staircases_per_layer: Duration::from_millis(100),
    };
    let size = ProbeSize::within(budget, time)?.ok_or(FittingTestFailure::NoSize(budget))?;
    assert_eq!(size.class_side, PROBE_SIDE);
    assert_eq!(size.layers, 9);
    Ok(())
}
