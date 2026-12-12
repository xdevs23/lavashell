// SPDX-License-Identifier: GPL-3.0-only
mod pacing;
mod robustness;

use super::measuring::{MeasureStep, round_schedule};
use super::*;
use crate::shader_calibration::probe_scenes::PROBE_SIDE;
use std::collections::HashSet;

#[derive(Debug, thiserror::Error)]
enum ProbingTestFailure {
    #[error(transparent)]
    Probe(#[from] ProbeFailure),
    #[error("the schedule ended without a cost table")]
    NoTable,
    #[error("the cost table has no entry for {0:?}")]
    MissingEntry(MenuGroup),
}

fn gpu_only(gpu: Duration) -> FrameTiming {
    FrameTiming { gpu, wall: None }
}

fn fed(
    probing: &mut Probing,
    mut drawn_in: impl FnMut(ProbeFrame, bool) -> FrameTiming,
) -> Result<CostTable, ProbingTestFailure> {
    while let Some(frame) = probing.next_frame() {
        let measuring = matches!(probing.phase, Phase::Measuring(_));
        if let Some(table) = probing.record(drawn_in(frame, measuring))? {
            return Ok(table);
        }
    }
    Err(ProbingTestFailure::NoTable)
}

#[test]
fn schedule_starts_with_three_clear_frames_and_abba_quads_cover_all_sixty_five_pairs() {
    let pairs: Vec<_> = ProbePair::every().collect();
    let drawing = (pairs.iter())
        .filter(|pair| matches!(pair, ProbePair::Drawing { .. }))
        .count();
    assert_eq!(
        (drawing, pairs.len() - drawing),
        (1 + 2 + 3 + 3 + 3 + 4 + 6 + 6 + 5 + 5 + 6 + 8 + 1, 12)
    );
    let round = round_schedule(true, [pairs[0]]);
    assert_eq!(round[0], MeasureStep::Clear);
    let sides: Vec<_> = round[1..]
        .iter()
        .filter_map(|step| match step {
            MeasureStep::Clear => None,
            MeasureStep::Pair(frame) => Some(frame.side),
        })
        .collect();
    assert_eq!(sides, [Side::Split, Side::Full, Side::Full, Side::Split]);

    let mut probing = Probing::new(Duration::from_micros(2));
    for _ in 0..3 {
        assert_eq!(
            probing.next_frame().map(ProbeFrame::scene),
            Some(ProbeScene::Clear)
        );
        assert!(matches!(
            probing.record(gpu_only(Duration::from_micros(50))),
            Ok(None)
        ));
    }
    assert_ne!(
        probing.next_frame().map(ProbeFrame::scene),
        Some(ProbeScene::Clear)
    );
}

#[test]
fn slow_gpu_keeps_every_workload_at_initial_size_and_never_aborts_on_time()
-> Result<(), ProbingTestFailure> {
    let mut probing = Probing::new(Duration::from_micros(10));
    let mut seen_sizes: HashMap<ProbeScene, HashSet<ProbeSize>> = HashMap::new();
    let table = fed(&mut probing, |frame, _measuring| {
        seen_sizes
            .entry(frame.scene())
            .or_default()
            .extend([frame.size()]);
        gpu_only(match frame.kind {
            FrameKind::Clear => Duration::from_millis(50),
            FrameKind::Pair(PairFrame {
                pair: ProbePair::Drawing { .. },
                side: Side::Split,
            }) => Duration::from_millis(200),
            FrameKind::Pair(PairFrame {
                pair: ProbePair::Drawing { .. },
                side: Side::Full,
            }) => Duration::from_millis(400),
            FrameKind::Pair(PairFrame {
                pair: ProbePair::Switching { .. },
                side: Side::Split,
            }) => Duration::from_millis(600),
            FrameKind::Pair(PairFrame {
                pair: ProbePair::Switching { .. },
                side: Side::Full,
            }) => Duration::from_millis(300),
        })
    })?;
    assert!(table.prices_every_served_class());
    assert_eq!(
        table.probe_pixels().get(),
        ProbeSize::INITIAL.class_pixels()
    );
    for class in MenuGroup::ALL {
        assert_eq!(
            seen_sizes.get(&ProbeScene::Class(class)),
            Some(&HashSet::from([ProbeSize::INITIAL]))
        );
        if class != MenuGroup::Full {
            assert_eq!(
                seen_sizes.get(&ProbeScene::Staircase(class)),
                Some(&HashSet::from([ProbeSize::INITIAL_STAIRCASE]))
            );
        }
    }
    Ok(())
}

#[test]
fn fast_workloads_step_up_incrementally_above_clear_overhead() -> Result<(), ProbingTestFailure> {
    let clear_time = Duration::from_micros(100);
    let mut probing = Probing::new(Duration::from_micros(2));
    let mut rects_steps = Vec::new();
    let table = fed(&mut probing, |frame, _measuring| {
        if frame.scene() == ProbeScene::Class(MenuGroup::Rects)
            && !rects_steps.contains(&frame.size())
        {
            rects_steps.push(frame.size());
        }
        gpu_only(match frame.kind {
            FrameKind::Clear => clear_time,
            FrameKind::Pair(PairFrame {
                pair: ProbePair::Drawing { .. },
                side,
            }) => {
                let per_pixel = match side {
                    Side::Split => 1,
                    Side::Full => 2,
                };
                clear_time + Duration::from_nanos(frame.size().class_pixels() * per_pixel)
            }
            FrameKind::Pair(PairFrame {
                pair: ProbePair::Switching { .. },
                side,
            }) => {
                let per_layer = match side {
                    Side::Split => Duration::from_micros(60),
                    Side::Full => Duration::from_micros(30),
                };
                clear_time + per_layer * frame.size().layers
            }
        })
    })?;
    assert!(table.prices_every_served_class());
    assert_eq!(
        rects_steps,
        [
            ProbeSize {
                class_side: 64,
                layers: 1,
            },
            ProbeSize {
                class_side: 128,
                layers: 1,
            },
            ProbeSize {
                class_side: PROBE_SIDE,
                layers: 1,
            },
            ProbeSize {
                class_side: PROBE_SIDE,
                layers: 2,
            },
        ]
    );
    Ok(())
}

#[test]
fn clock_floor_drives_growth_when_clear_overhead_is_small() -> Result<(), ProbingTestFailure> {
    let clock_floor = Duration::from_micros(200);
    let mut probing = Probing::new(clock_floor);
    let mut rects_measured_size = ProbeSize::INITIAL;
    let table = fed(&mut probing, |frame, measuring| {
        gpu_only(match frame.kind {
            FrameKind::Clear => Duration::from_micros(2),
            FrameKind::Pair(PairFrame {
                pair: ProbePair::Drawing { class, .. },
                ..
            }) => {
                if measuring && class == MenuGroup::Rects {
                    rects_measured_size = frame.size();
                }
                Duration::from_nanos(frame.size().class_pixels())
            }
            FrameKind::Pair(PairFrame {
                pair: ProbePair::Switching { .. },
                ..
            }) => Duration::from_micros(50) * frame.size().layers,
        })
    })?;
    assert!(table.prices_every_served_class());
    assert_eq!(
        rects_measured_size,
        ProbeSize {
            class_side: PROBE_SIDE,
            layers: 4,
        }
    );
    assert!(Duration::from_nanos(rects_measured_size.class_pixels()) >= clock_floor);
    Ok(())
}

#[test]
fn per_class_sizing_subtracts_clear_overhead_for_unbiased_drawing_and_switching_costs()
-> Result<(), ProbingTestFailure> {
    let clear_time = Duration::from_micros(100);
    let switch_cost_ns = 500_u64;
    let mut probing = Probing::new(Duration::from_micros(2));
    let mut measured_sizes: HashMap<(ProbeScene, Side), HashSet<ProbeSize>> = HashMap::new();
    let table = fed(&mut probing, |frame, measuring| {
        if measuring && let FrameKind::Pair(PairFrame { side, .. }) = frame.kind {
            measured_sizes
                .entry((frame.scene(), side))
                .or_default()
                .extend([frame.size()]);
        }
        gpu_only(match frame.kind {
            FrameKind::Clear => clear_time,
            FrameKind::Pair(PairFrame {
                pair: ProbePair::Drawing { class, .. },
                side,
            }) => {
                let ns_per_pixel = match (class, side) {
                    (MenuGroup::Rects, Side::Split) => 1,
                    (MenuGroup::Rects, Side::Full) => 3,
                    (MenuGroup::Full, _) => 100,
                    (_, Side::Split) => 10,
                    (_, Side::Full) => 20,
                };
                clear_time + Duration::from_nanos(frame.size().class_pixels() * ns_per_pixel)
            }
            FrameKind::Pair(PairFrame {
                pair: ProbePair::Switching { group },
                side,
            }) => {
                let (split_pp, full_pp) = match group {
                    MenuGroup::Rects => (1_u64, 3_u64),
                    _ => (10_u64, 20_u64),
                };
                let stair_pixels = frame.size().staircase_class_pixels();
                let switches = frame.size().staircase_switches();
                match side {
                    Side::Full => clear_time + Duration::from_nanos(stair_pixels * 2 * full_pp),
                    Side::Split => {
                        let work = stair_pixels * (split_pp + full_pp) + switches * switch_cost_ns;
                        clear_time + Duration::from_nanos(work)
                    }
                }
            }
        })
    })?;
    let rects_split = measured_sizes
        .get(&(ProbeScene::Class(MenuGroup::Rects), Side::Split))
        .and_then(|set| set.iter().copied().next())
        .ok_or(ProbingTestFailure::MissingEntry(MenuGroup::Rects))?;
    let rects_full = measured_sizes
        .get(&(ProbeScene::Class(MenuGroup::Rects), Side::Full))
        .and_then(|set| set.iter().copied().next())
        .ok_or(ProbingTestFailure::MissingEntry(MenuGroup::Rects))?;
    let full_size = measured_sizes
        .get(&(ProbeScene::Class(MenuGroup::Full), Side::Full))
        .and_then(|set| set.iter().copied().next())
        .ok_or(ProbingTestFailure::MissingEntry(MenuGroup::Full))?;
    assert_eq!(
        measured_sizes[&(ProbeScene::Class(MenuGroup::Rects), Side::Split)].len(),
        1
    );
    assert_eq!(
        measured_sizes[&(ProbeScene::Class(MenuGroup::Rects), Side::Full)].len(),
        1
    );
    assert_eq!(full_size, ProbeSize::INITIAL);
    assert!(rects_split.class_pixels() > rects_full.class_pixels());
    assert!(rects_full.class_pixels() > full_size.class_pixels());

    let probe_pixels = u128::from(table.probe_pixels().get());
    assert_eq!(
        table
            .drawing_of(MenuGroup::Rects, MenuGroup::Rects)
            .map(|time| time.as_nanos()),
        Some(probe_pixels)
    );
    assert_eq!(
        table
            .drawing_of(MenuGroup::Full, MenuGroup::Rects)
            .map(|time| time.as_nanos()),
        Some(probe_pixels * 3)
    );
    assert_eq!(
        table
            .drawing_of(MenuGroup::Full, MenuGroup::Full)
            .map(|time| time.as_nanos()),
        Some(probe_pixels * 100)
    );
    for group in MenuGroup::ALL {
        if group != MenuGroup::Full {
            assert_eq!(
                table.switching_of(group),
                Some(Duration::from_nanos(switch_cost_ns)),
                "{group:?}"
            );
        }
    }
    Ok(())
}

#[test]
fn zero_ns_initial_probe_grows_until_measurable_and_succeeds() -> Result<(), ProbingTestFailure> {
    let mut probing = Probing::new(Duration::from_micros(20));
    let table = fed(&mut probing, |frame, _measuring| {
        gpu_only(match frame.kind {
            FrameKind::Clear => Duration::ZERO,
            FrameKind::Pair(PairFrame {
                pair: ProbePair::Drawing { .. },
                ..
            }) => {
                if frame.size().class_pixels() < u64::from(PROBE_SIDE) * u64::from(PROBE_SIDE) {
                    Duration::ZERO
                } else {
                    Duration::from_nanos(frame.size().class_pixels())
                }
            }
            FrameKind::Pair(PairFrame {
                pair: ProbePair::Switching { .. },
                ..
            }) => {
                if frame.size().layers < 2 {
                    Duration::ZERO
                } else {
                    Duration::from_micros(20) * frame.size().layers
                }
            }
        })
    })?;
    assert!(table.prices_every_served_class());
    Ok(())
}

#[test]
fn stuck_zero_gpu_clock_fails_early_without_exploding_layers() {
    let mut with_wall = Probing::new(Duration::from_micros(20));
    let mut max_layers_with_wall = 0_u32;
    let outcome = fed(&mut with_wall, |frame, _measuring| {
        max_layers_with_wall = max_layers_with_wall.max(frame.size().layers);
        FrameTiming {
            gpu: Duration::ZERO,
            wall: Some(Duration::from_micros(200)),
        }
    });
    assert!(matches!(
        outcome,
        Err(ProbingTestFailure::Probe(ProbeFailure::ZeroFrameTime))
    ));
    assert_eq!(max_layers_with_wall, 1);

    let mut without_wall = Probing::new(Duration::from_micros(20));
    let mut max_layers_without_wall = 0_u32;
    let outcome = fed(&mut without_wall, |frame, _measuring| {
        max_layers_without_wall = max_layers_without_wall.max(frame.size().layers);
        gpu_only(Duration::ZERO)
    });
    assert!(matches!(
        outcome,
        Err(ProbingTestFailure::Probe(ProbeFailure::ZeroFrameTime))
    ));
    assert!(max_layers_without_wall <= 2, "{max_layers_without_wall}");
}

#[test]
fn measured_pair_frame_reporting_zero_time_stops_with_zero_frame_time() {
    let mut probing = Probing::new(Duration::from_micros(2));
    let outcome = fed(&mut probing, |frame, measuring| {
        if measuring && frame.scene() != ProbeScene::Clear {
            return gpu_only(Duration::ZERO);
        }
        gpu_only(match frame.kind {
            FrameKind::Clear => Duration::from_micros(10),
            FrameKind::Pair(_) => Duration::from_micros(50),
        })
    });
    assert!(matches!(
        outcome,
        Err(ProbingTestFailure::Probe(ProbeFailure::ZeroFrameTime))
    ));
}
