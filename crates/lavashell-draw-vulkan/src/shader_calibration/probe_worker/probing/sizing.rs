// SPDX-License-Identifier: GPL-3.0-only
use super::{FrameTiming, PairFrame, ProbeFailure, ProbePair, Side};
use crate::shader_calibration::probe_scenes::{ProbeScene, ProbeSize};
use lavashell_draw_gpu::CostTable;
use lavashell_draw_shaders::MenuGroup;
use std::collections::VecDeque;
use std::time::Duration;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(super) enum SizingKey {
    Drawing { shader: MenuGroup, class: MenuGroup },
    Switching { group: MenuGroup, side: Side },
}

pub(super) struct SizingWorkload {
    pub(super) key: SizingKey,
    pub(super) scene: ProbeScene,
    pub(super) representative: PairFrame,
    pub(super) current_size: ProbeSize,
    pub(super) peak_size: ProbeSize,
    pub(super) peak_time: Duration,
    pub(super) rechecking: bool,
}

impl SizingKey {
    pub(super) const fn of(frame: PairFrame) -> Self {
        match frame.pair {
            ProbePair::Drawing { group, class } => match frame.side {
                Side::Split => Self::Drawing {
                    shader: group,
                    class,
                },
                Side::Full => Self::Drawing {
                    shader: MenuGroup::Full,
                    class,
                },
            },
            ProbePair::Switching { group } => Self::Switching {
                group,
                side: frame.side,
            },
        }
    }

    pub(super) const fn scene(self) -> ProbeScene {
        match self {
            Self::Drawing { class, .. } => ProbeScene::Class(class),
            Self::Switching { group, .. } => ProbeScene::Staircase(group),
        }
    }
}

pub(super) fn work_of(scene: ProbeScene, size: ProbeSize) -> u64 {
    match scene {
        ProbeScene::Class(_) => size.class_pixels(),
        ProbeScene::Clear | ProbeScene::Staircase(_) => u64::from(size.layers),
    }
}

pub(super) fn effective_target(raw_target: Duration, budget: Option<Duration>) -> Duration {
    match budget {
        Some(limit) => raw_target.min(limit),
        None => raw_target,
    }
}

fn predicted_gpu_nanos(
    scene: ProbeScene,
    current_size: ProbeSize,
    next_size: ProbeSize,
    measured_gpu: Duration,
) -> u128 {
    let current_work = u128::from(work_of(scene, current_size)).max(1);
    let next_work = u128::from(work_of(scene, next_size));
    measured_gpu.as_nanos().saturating_mul(next_work) / current_work
}

pub(super) fn scaled_duration(
    scene: ProbeScene,
    from_size: ProbeSize,
    to_size: ProbeSize,
    measured_gpu: Duration,
) -> Duration {
    let nanos = predicted_gpu_nanos(scene, from_size, to_size, measured_gpu);
    Duration::from_nanos(u64::try_from(nanos).unwrap_or(u64::MAX))
}

pub(super) fn shrunk_to_budget(
    scene: ProbeScene,
    measured_size: ProbeSize,
    measured_gpu: Duration,
    budget: Duration,
) -> ProbeSize {
    let mut size = measured_size;
    while predicted_gpu_nanos(scene, measured_size, size, measured_gpu) > budget.as_nanos() {
        let Some(smaller) = size.shrunk(scene) else {
            break;
        };
        size = smaller;
    }
    size
}

pub(super) fn within_budget(
    scene: ProbeScene,
    current_size: ProbeSize,
    next_size: ProbeSize,
    measured_gpu: Duration,
    budget: Option<Duration>,
) -> bool {
    budget.is_none_or(|limit| {
        predicted_gpu_nanos(scene, current_size, next_size, measured_gpu) <= limit.as_nanos()
    })
}

fn hit_plateau(workload: &SizingWorkload) -> bool {
    let ratio = 100 / CostTable::COST_SAVINGS_PERCENT;
    u128::from(work_of(workload.scene, workload.current_size))
        >= u128::from(work_of(workload.scene, workload.peak_size)) * ratio
}

pub(super) fn pop_next_sizing(
    queue: &mut VecDeque<SizingWorkload>,
    raw_target: Duration,
    budget: Option<Duration>,
) -> Option<SizingWorkload> {
    let target = effective_target(raw_target, budget);
    while let Some(workload) = queue.pop_front() {
        if workload.peak_time < target
            && within_budget(
                workload.scene,
                workload.peak_size,
                workload.current_size,
                workload.peak_time,
                budget,
            )
        {
            return Some(workload);
        }
    }
    None
}

pub(super) fn step_sizing(
    active: &mut SizingWorkload,
    timing: FrameTiming,
    raw_target: Duration,
    budget: Option<Duration>,
) -> Result<Option<(ProbeSize, Duration)>, ProbeFailure> {
    if let Some(limit) = budget
        && timing.gpu > limit
    {
        return Ok(Some(if active.peak_time.is_zero() {
            (active.current_size, timing.gpu)
        } else {
            let safe = shrunk_to_budget(active.scene, active.peak_size, active.peak_time, limit);
            let safe_gpu = scaled_duration(active.scene, active.peak_size, safe, active.peak_time);
            (safe, safe_gpu)
        }));
    }
    let work_ratio = u128::from(work_of(active.scene, active.current_size))
        / u128::from(work_of(active.scene, active.peak_size)).max(1);
    let spike_limit = active
        .peak_time
        .as_nanos()
        .saturating_mul(work_ratio.saturating_mul(2));
    if !active.peak_time.is_zero() && timing.gpu.as_nanos() > spike_limit {
        if active.rechecking {
            return Ok(Some((active.peak_size, active.peak_time)));
        }
        active.rechecking = true;
        return Ok(None);
    }
    active.rechecking = false;
    let target_time = effective_target(raw_target, budget);
    if timing.gpu >= target_time {
        return Ok(Some((active.current_size, timing.gpu)));
    }
    if timing.gpu > active.peak_time {
        active.peak_time = timing.gpu;
        active.peak_size = active.current_size;
    }
    if active.peak_time.is_zero() && timing.wall.is_some_and(|wall| wall >= target_time) {
        return Err(ProbeFailure::ZeroFrameTime);
    }
    if hit_plateau(active) {
        return if active.peak_time.is_zero() {
            Err(ProbeFailure::ZeroFrameTime)
        } else {
            Ok(Some((active.peak_size, active.peak_time)))
        };
    }
    if let Some(next_size) = active.current_size.grown()
        && within_budget(
            active.scene,
            active.current_size,
            next_size,
            timing.gpu,
            budget,
        )
    {
        active.current_size = next_size;
        return Ok(None);
    }
    if active.peak_time.is_zero() {
        return Err(ProbeFailure::ZeroFrameTime);
    }
    Ok(Some((active.peak_size, active.peak_time)))
}
