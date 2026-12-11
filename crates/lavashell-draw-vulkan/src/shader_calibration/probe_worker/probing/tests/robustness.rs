// SPDX-License-Identifier: GPL-3.0-only
use super::*;

#[test]
fn constant_nonzero_timer_stops_growing_on_plateau_without_hanging()
-> Result<(), ProbingTestFailure> {
    let mut probing = Probing::new(Duration::from_micros(2));
    let mut total_frames = 0_usize;
    let table = fed(&mut probing, |_, _| {
        total_frames += 1;
        gpu_only(Duration::from_micros(10))
    })?;
    assert!(table.prices_every_served_class());
    assert_eq!(
        table.probe_pixels().get(),
        ProbeSize::INITIAL.class_pixels()
    );
    assert!(total_frames < 750, "too many frames: {total_frames}");
    Ok(())
}

#[test]
fn cold_first_warm_up_spike_does_not_lock_workload_at_initial_size()
-> Result<(), ProbingTestFailure> {
    let clear_time = Duration::from_micros(100);
    let mut probing = Probing::new(Duration::from_micros(2));
    let rects_pair = ProbePair::Drawing {
        group: MenuGroup::Rects,
        class: MenuGroup::Rects,
    };
    let mut rects_warm_calls = 0_usize;
    let mut rects_measured = HashSet::new();
    let table = fed(&mut probing, |frame, measuring| {
        let FrameKind::Pair(PairFrame { pair, side }) = frame.kind else {
            return gpu_only(clear_time);
        };
        if !measuring && pair == rects_pair && side == Side::Split && frame.size().class_side == 64
        {
            rects_warm_calls += 1;
            if rects_warm_calls == 1 {
                return gpu_only(Duration::from_millis(50));
            }
        }
        if measuring && pair == rects_pair && side == Side::Split {
            rects_measured.extend([frame.size()]);
        }
        gpu_only(match pair {
            ProbePair::Drawing { .. } => {
                let per_pixel = match side {
                    Side::Split => 1,
                    Side::Full => 2,
                };
                clear_time + Duration::from_nanos(frame.size().class_pixels() * per_pixel)
            }
            ProbePair::Switching { .. } => {
                clear_time + Duration::from_micros(100) * frame.size().layers
            }
        })
    })?;
    assert!(table.prices_every_served_class());
    assert_eq!(rects_warm_calls, 2);
    assert_eq!(
        rects_measured,
        HashSet::from([ProbeSize {
            class_side: PROBE_SIDE,
            layers: 2,
        }])
    );
    Ok(())
}

#[test]
fn preemption_spikes_in_clearing_sizing_and_measuring_are_rejected_cleanly()
-> Result<(), ProbingTestFailure> {
    let clear_time = Duration::from_micros(100);
    let spike = Duration::from_millis(50);
    let mut probing = Probing::new(Duration::from_micros(2));
    let mut clear_calls = 0_usize;
    let mut measuring_clear_calls = 0_usize;
    let mut rects_sizing_calls = 0_usize;
    let mut rects_measured_calls = 0_usize;
    let mut rects_measured_size = ProbeSize::INITIAL;
    let target_pair = ProbePair::Drawing {
        group: MenuGroup::Rects,
        class: MenuGroup::Rects,
    };
    let table = fed(&mut probing, |frame, measuring| {
        if frame.scene() == ProbeScene::Clear {
            clear_calls += 1;
            if measuring {
                measuring_clear_calls += 1;
            }
            if clear_calls == 2 || measuring_clear_calls == 1 {
                return gpu_only(spike);
            }
            return gpu_only(clear_time);
        }
        let FrameKind::Pair(PairFrame { pair, side }) = frame.kind else {
            return gpu_only(clear_time);
        };
        if !measuring
            && pair == target_pair
            && side == Side::Split
            && frame.size().class_side == 128
        {
            rects_sizing_calls += 1;
            if rects_sizing_calls == 1 {
                return gpu_only(spike);
            }
        }
        if measuring && pair == target_pair {
            if side == Side::Split {
                rects_measured_size = frame.size();
            }
            rects_measured_calls += 1;
            if rects_measured_calls == 1 {
                return gpu_only(spike);
            }
        }
        gpu_only(match pair {
            ProbePair::Drawing { .. } => {
                let per_pixel = match side {
                    Side::Split => 1,
                    Side::Full => 2,
                };
                clear_time + Duration::from_nanos(frame.size().class_pixels() * per_pixel)
            }
            ProbePair::Switching { .. } => {
                clear_time + Duration::from_micros(100) * frame.size().layers
            }
        })
    })?;
    assert_eq!(rects_sizing_calls, 2);
    assert_eq!(
        rects_measured_size,
        ProbeSize {
            class_side: PROBE_SIDE,
            layers: 2,
        }
    );
    assert_eq!(rects_measured_calls, 12);
    assert_eq!(
        table
            .drawing_of(MenuGroup::Rects, MenuGroup::Rects)
            .map(|time| time.as_nanos()),
        Some(u128::from(table.probe_pixels().get()))
    );
    Ok(())
}

#[test]
fn noiseless_pairs_converge_in_two_quads_while_a_noisy_pair_takes_extra_quads()
-> Result<(), ProbingTestFailure> {
    let mut probing = Probing::new(Duration::from_micros(2));
    let noisy_pair = ProbePair::Drawing {
        group: MenuGroup::Rects,
        class: MenuGroup::Rects,
    };
    let mut measured_frames: HashMap<ProbePair, usize> = HashMap::new();
    let table = fed(&mut probing, |frame, measuring| {
        let FrameKind::Pair(PairFrame { pair, side }) = frame.kind else {
            return gpu_only(Duration::from_micros(10));
        };
        if !measuring {
            return gpu_only(Duration::from_micros(100));
        }
        let count = measured_frames.entry(pair).or_default();
        let quad = *count / 4;
        *count += 1;
        let base = match side {
            Side::Split => 100_000_u64,
            Side::Full => 200_000_u64,
        };
        let nanos = if pair == noisy_pair {
            let offsets = [12_000_i64, -12_000, 4_000, -4_000];
            let offset = offsets[quad % offsets.len()];
            base.saturating_add_signed(offset)
        } else {
            base
        };
        gpu_only(Duration::from_nanos(nanos))
    })?;
    let noisy_count = measured_frames.get(&noisy_pair).copied().unwrap_or(0);
    assert!(noisy_count > 16, "got {noisy_count} frames");
    assert_eq!(noisy_count % 4, 0);
    for pair in ProbePair::every() {
        if pair != noisy_pair {
            assert_eq!(measured_frames.get(&pair).copied(), Some(8), "{pair:?}");
        }
    }
    let split = table
        .drawing_of(MenuGroup::Rects, MenuGroup::Rects)
        .ok_or(ProbingTestFailure::MissingEntry(MenuGroup::Rects))?;
    assert!(
        split.abs_diff(Duration::from_micros(90)) <= Duration::from_micros(4),
        "{split:?}"
    );
    Ok(())
}
