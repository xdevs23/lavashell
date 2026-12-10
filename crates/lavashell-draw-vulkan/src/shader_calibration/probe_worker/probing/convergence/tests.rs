// SPDX-License-Identifier: GPL-3.0-only
use super::*;

fn push_quad(
    stats: &mut QuadStats,
    s0: Duration,
    f0: Duration,
    f1: Duration,
    s1: Duration,
) -> Result<(), TryFromIntError> {
    stats.record(Side::Split, s0)?;
    stats.record(Side::Full, f0)?;
    stats.record(Side::Full, f1)?;
    stats.record(Side::Split, s1)?;
    Ok(())
}

#[test]
fn noiseless_quads_converge_after_two_quads() -> Result<(), TryFromIntError> {
    let mut stats = QuadStats::default();
    let split = Duration::from_micros(20);
    let full = Duration::from_micros(40);
    push_quad(&mut stats, split, full, full, split)?;
    assert!(!stats.is_converged());
    push_quad(&mut stats, split, full, full, split)?;
    assert!(stats.is_converged());
    assert_eq!(stats.median_double_nanos(Side::Split), Some(40_000));
    assert_eq!(stats.median_double_nanos(Side::Full), Some(80_000));
    assert_eq!(stats.median_double_diff(), Some(-40_000));
    Ok(())
}

#[test]
fn single_preemption_spike_is_rejected_in_three_quads_without_stalling_or_overflowing()
-> Result<(), TryFromIntError> {
    let mut stats = QuadStats::default();
    let split = Duration::from_micros(20);
    let full = Duration::from_micros(40);
    let spike = Duration::from_secs(10_000);
    push_quad(&mut stats, spike, full, full, split)?;
    push_quad(&mut stats, split, full, full, split)?;
    assert!(!stats.is_converged());
    push_quad(&mut stats, split, full, full, split)?;
    assert!(stats.is_converged());
    assert_eq!(stats.median_double_nanos(Side::Split), Some(40_000));
    assert_eq!(stats.median_double_nanos(Side::Full), Some(80_000));
    assert_eq!(stats.median_double_diff(), Some(-40_000));
    Ok(())
}

#[test]
fn negative_and_positive_diffs_and_large_durations_converge_cleanly() -> Result<(), TryFromIntError>
{
    let mut negative = QuadStats::default();
    let small = Duration::from_secs(100_000);
    let large = Duration::from_secs(200_000);
    push_quad(&mut negative, small, large, large, small)?;
    push_quad(&mut negative, small, large, large, small)?;
    assert!(negative.is_converged());
    assert_eq!(
        negative.median_double_diff(),
        Some(-200_000_i128 * 1_000_000_000)
    );

    let mut positive = QuadStats::default();
    push_quad(&mut positive, large, small, small, large)?;
    push_quad(&mut positive, large, small, small, large)?;
    assert!(positive.is_converged());
    assert_eq!(
        positive.median_double_diff(),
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

    let mut zero = ClearStats::default();
    zero.record(Duration::ZERO);
    assert!(!zero.is_converged(Duration::from_micros(20)));
    zero.record(Duration::ZERO);
    assert!(zero.is_converged(Duration::from_micros(20)));
    assert_eq!(zero.median_nanos(), Some(0));
}
