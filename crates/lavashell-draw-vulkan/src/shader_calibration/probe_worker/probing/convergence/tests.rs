// SPDX-License-Identifier: GPL-3.0-only
use super::*;

fn push_quad(stats: &mut QuadStats, s0: Duration, f0: Duration, f1: Duration, s1: Duration) {
    stats.record(Side::Split, s0);
    stats.record(Side::Full, f0);
    stats.record(Side::Full, f1);
    stats.record(Side::Split, s1);
}

#[test]
fn noiseless_quads_converge_after_two_quads() -> Result<(), TryFromIntError> {
    let mut stats = QuadStats::default();
    let split = Duration::from_micros(20);
    let full = Duration::from_micros(40);
    push_quad(&mut stats, split, full, full, split);
    assert!(!stats.is_converged(1, 1, 0));
    push_quad(&mut stats, split, full, full, split);
    assert!(stats.is_converged(1, 1, 0));
    assert_eq!(stats.median_double_nanos(Side::Split), Some(40_000));
    assert_eq!(stats.median_double_nanos(Side::Full), Some(80_000));
    assert_eq!(stats.median_normalized_double_diff(1, 1, 0)?, Some(-40_000));
    Ok(())
}

#[test]
fn single_preemption_spike_is_rejected_in_three_quads_without_stalling_or_overflowing()
-> Result<(), TryFromIntError> {
    let mut stats = QuadStats::default();
    let split = Duration::from_micros(20);
    let full = Duration::from_micros(40);
    let spike = Duration::from_secs(10_000);
    push_quad(&mut stats, spike, full, full, split);
    push_quad(&mut stats, split, full, full, split);
    assert!(!stats.is_converged(1, 1, 0));
    push_quad(&mut stats, split, full, full, split);
    assert!(stats.is_converged(1, 1, 0));
    assert_eq!(stats.median_double_nanos(Side::Split), Some(40_000));
    assert_eq!(stats.median_double_nanos(Side::Full), Some(80_000));
    assert_eq!(stats.median_normalized_double_diff(1, 1, 0)?, Some(-40_000));
    Ok(())
}

#[test]
fn negative_and_positive_diffs_and_large_durations_converge_cleanly() -> Result<(), TryFromIntError>
{
    let mut negative = QuadStats::default();
    let small = Duration::from_secs(100_000);
    let large = Duration::from_secs(200_000);
    push_quad(&mut negative, small, large, large, small);
    push_quad(&mut negative, small, large, large, small);
    assert!(negative.is_converged(1, 1, 0));
    assert_eq!(
        negative.median_normalized_double_diff(1, 1, 0)?,
        Some(-200_000_i128 * 1_000_000_000)
    );

    let mut positive = QuadStats::default();
    push_quad(&mut positive, large, small, small, large);
    push_quad(&mut positive, large, small, small, large);
    assert!(positive.is_converged(1, 1, 0));
    assert_eq!(
        positive.median_normalized_double_diff(1, 1, 0)?,
        Some(200_000_i128 * 1_000_000_000)
    );
    Ok(())
}

#[test]
fn clear_stats_rejects_single_spike_in_three_samples_and_accepts_zero_clear() {
    let mut spiked = ClearStats::default();
    spiked.record(Duration::from_millis(10));
    spiked.record(Duration::from_micros(50));
    assert!(!spiked.is_converged(Duration::from_micros(100)));
    spiked.record(Duration::from_micros(50));
    assert!(spiked.is_converged(Duration::from_micros(100)));
    assert_eq!(spiked.median_nanos(), Some(50_000));
    assert_eq!(spiked.min_nanos(), Some(50_000));

    let mut zero = ClearStats::default();
    zero.record(Duration::ZERO);
    assert!(!zero.is_converged(Duration::from_micros(20)));
    zero.record(Duration::ZERO);
    assert!(zero.is_converged(Duration::from_micros(20)));
    assert_eq!(zero.median_nanos(), Some(0));
}

#[test]
fn mismatched_side_sizes_gate_scaled_noise_and_preserve_abba_normalized_diff()
-> Result<(), TryFromIntError> {
    let clear = Duration::from_micros(100);
    let clear_nanos = clear.as_nanos();
    let split = clear + Duration::from_micros(160);
    let full_low = clear + Duration::from_micros(45);
    let full_high = clear + Duration::from_micros(55);

    let mut noisy = QuadStats::default();
    push_quad(&mut noisy, split, full_low, full_low, split);
    push_quad(&mut noisy, split, full_high, full_high, split);
    assert!(!noisy.is_converged(16, 1, clear_nanos));

    let full_clean = clear + Duration::from_micros(50);
    push_quad(&mut noisy, split, full_clean, full_clean, split);
    push_quad(&mut noisy, split, full_clean, full_clean, split);
    push_quad(&mut noisy, split, full_clean, full_clean, split);
    assert!(noisy.is_converged(16, 1, clear_nanos));
    assert_eq!(
        noisy.median_normalized_double_diff(16, 1, clear_nanos)?,
        Some(2 * (160_000_i128 - 16 * 50_000_i128))
    );

    let mut drifted = QuadStats::default();
    let split_base = Duration::from_micros(40);
    let full_base = Duration::from_micros(20);
    let step = Duration::from_micros(2);
    push_quad(
        &mut drifted,
        clear + split_base,
        clear + full_base + step,
        clear + full_base + step * 2,
        clear + split_base + step * 3,
    );
    push_quad(
        &mut drifted,
        clear + split_base + step * 4,
        clear + full_base + step * 5,
        clear + full_base + step * 6,
        clear + split_base + step * 7,
    );
    assert_eq!(
        drifted.median_normalized_double_diff(1, 1, clear_nanos)?,
        Some(2 * (40_000_i128 - 20_000_i128))
    );
    assert_eq!(
        drifted.median_normalized_double_diff(4, 1, clear_nanos)?,
        Some(i128::midpoint(
            (2 * 40_000_i128 + 3 * 2_000_i128) - 4 * (2 * 20_000_i128 + 3 * 2_000_i128),
            (2 * 40_000_i128 + 11 * 2_000_i128) - 4 * (2 * 20_000_i128 + 11 * 2_000_i128),
        ))
    );
    Ok(())
}
