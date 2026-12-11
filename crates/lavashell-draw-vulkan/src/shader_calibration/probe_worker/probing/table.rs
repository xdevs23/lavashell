// SPDX-License-Identifier: GPL-3.0-only
use super::convergence::{ClearStats, QuadStats, median_duration};
use super::sizing::SizingKey;
use super::{PairFrame, ProbeFailure, ProbePair, Side};
use crate::shader_calibration::probe_scenes::ProbeSize;
use lavashell_draw_gpu::CostTable;
use lavashell_draw_shaders::MenuGroup;
use std::collections::HashMap;
use std::num::{NonZeroU64, TryFromIntError};
use std::time::Duration;

fn nanos(time: Duration) -> Result<i128, TryFromIntError> {
    i128::try_from(time.as_nanos())
}

fn scale_pure_double_nanos(
    raw_double_nanos: u128,
    clear_nanos: u128,
    probe_pixels: u64,
    measured_pixels: u64,
) -> Result<Duration, TryFromIntError> {
    let pure_double = raw_double_nanos.saturating_sub(clear_nanos.saturating_mul(2));
    let denominator = u128::from(measured_pixels) * 2;
    let scaled = match pure_double.checked_mul(u128::from(probe_pixels)) {
        Some(numerator) => numerator / denominator,
        None => (pure_double / 2) * u128::from(probe_pixels) / u128::from(measured_pixels),
    };
    Ok(Duration::from_nanos(u64::try_from(scaled)?))
}

fn pair_sizes(
    sizes: &HashMap<SizingKey, ProbeSize>,
    pair: ProbePair,
) -> Result<(ProbeSize, ProbeSize), ProbeFailure> {
    let split_key = SizingKey::of(PairFrame {
        pair,
        side: Side::Split,
    });
    let full_key = SizingKey::of(PairFrame {
        pair,
        side: Side::Full,
    });
    let split = sizes
        .get(&split_key)
        .copied()
        .ok_or(ProbeFailure::MissingSamples)?;
    let full = sizes
        .get(&full_key)
        .copied()
        .ok_or(ProbeFailure::MissingSamples)?;
    Ok((split, full))
}

pub(super) fn build_cost_table(
    sizes: &HashMap<SizingKey, ProbeSize>,
    clear_stats: &ClearStats,
    stats: &HashMap<ProbePair, QuadStats>,
) -> Result<CostTable, ProbeFailure> {
    let clear_nanos = clear_stats
        .median_nanos()
        .ok_or(ProbeFailure::MissingSamples)?;
    let max_pixels = (sizes.iter())
        .filter_map(|(key, size)| match key {
            SizingKey::Drawing { .. } => Some(size.class_pixels()),
            SizingKey::Switching { .. } => None,
        })
        .max()
        .ok_or(ProbeFailure::MissingSamples)?;
    let probe_pixels = NonZeroU64::try_from(max_pixels)?;
    let mut table = CostTable::new(probe_pixels);
    let mut full_by_class: HashMap<MenuGroup, Vec<Duration>> = HashMap::new();
    for pair in ProbePair::every() {
        let ProbePair::Drawing { group, class } = pair else {
            continue;
        };
        let (split_size, full_size) = pair_sizes(sizes, pair)?;
        let pair_stats = stats.get(&pair).ok_or(ProbeFailure::MissingSamples)?;
        let split_double = pair_stats
            .median_double_nanos(Side::Split)
            .ok_or(ProbeFailure::MissingSamples)?;
        let full_double = pair_stats
            .median_double_nanos(Side::Full)
            .ok_or(ProbeFailure::MissingSamples)?;
        let split = scale_pure_double_nanos(
            split_double,
            clear_nanos,
            probe_pixels.get(),
            split_size.class_pixels(),
        )?;
        let full = scale_pure_double_nanos(
            full_double,
            clear_nanos,
            probe_pixels.get(),
            full_size.class_pixels(),
        )?;
        if group != MenuGroup::Full {
            table.set_drawing(group, class, split);
        }
        full_by_class.entry(class).or_default().push(full);
    }
    for class in MenuGroup::ALL {
        let times = full_by_class
            .get(&class)
            .ok_or(ProbeFailure::MissingSamples)?;
        let full = median_duration(times)?.ok_or(ProbeFailure::MissingSamples)?;
        table.set_drawing(MenuGroup::Full, class, full);
    }
    for pair in ProbePair::every() {
        let ProbePair::Switching { group } = pair else {
            continue;
        };
        let (split_size, full_size) = pair_sizes(sizes, pair)?;
        let pair_stats = stats.get(&pair).ok_or(ProbeFailure::MissingSamples)?;
        let switch_total = pair_stats
            .median_normalized_double_diff(
                u64::from(split_size.layers),
                u64::from(full_size.layers),
                clear_nanos,
            )?
            .ok_or(ProbeFailure::MissingSamples)?
            / 2;
        let drawn = |by: MenuGroup| {
            table
                .drawing_of(by, group)
                .ok_or(ProbeFailure::MissingSamples)
        };
        let class_pixels = i128::from(split_size.staircase_class_pixels());
        let switches = i128::from(split_size.staircase_switches().max(1));
        let pixel_delta = class_pixels * (nanos(drawn(group)?)? - nanos(drawn(MenuGroup::Full)?)?)
            / i128::from(probe_pixels.get());
        let per_switch = ((switch_total - pixel_delta) / switches).max(0);
        table.set_switching(group, Duration::from_nanos(u64::try_from(per_switch)?));
    }
    Ok(table)
}
