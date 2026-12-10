// SPDX-License-Identifier: GPL-3.0-only
use super::*;

const STAIRCASE_LAYER: Duration = Duration::from_millis(1);

#[derive(Debug, thiserror::Error)]
enum ProbingTestFailure {
    #[error(transparent)]
    Probe(#[from] ProbeFailure),
    #[error("the schedule ended without a cost table")]
    NoTable,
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
        _measuring => GPU_BUDGET,
    });
    assert!(
        matches!(fed, Err(ProbingTestFailure::Probe(ProbeFailure::GpuBudget { spent })) if spent > GPU_BUDGET),
        "{fed:?}"
    );
}

#[test]
fn a_warm_up_that_leaves_less_budget_than_one_round_of_staircases_takes_stops_the_probing() {
    let mut probing = Probing::new();
    let staircase = GPU_BUDGET / 24;
    let fed = fed(&mut probing, |frame, _size| match frame.pair {
        ProbePair::Drawing { .. } => Duration::from_micros(1),
        ProbePair::Switching { .. } => staircase,
    });
    let switching_pairs = 10;
    let frames_per_pair_in_a_round = 4;
    let one_round = staircase * switching_pairs * frames_per_pair_in_a_round;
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
        _measuring => Duration::ZERO,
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
