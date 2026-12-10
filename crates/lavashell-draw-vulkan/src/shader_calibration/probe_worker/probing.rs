// SPDX-License-Identifier: GPL-3.0-only
mod convergence;
mod table;

use super::ProbeFailure;
use crate::shader_calibration::probe_scenes::{ProbeScene, ProbeSize};
use convergence::{ClearStats, QuadStats};
use lavashell_draw_gpu::CostTable;
use lavashell_draw_shaders::{MenuGroup, MenuGroups, Partition};
use lavashell_enum_values::FlagSet;
use lavashell_enum_values::enum_with_values;
use std::collections::{HashMap, VecDeque};
use std::iter;
use std::mem;
use std::num::TryFromIntError;
use std::time::Duration;
use table::build_cost_table;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct FrameTiming {
    pub(super) gpu: Duration,
    pub(super) wall: Option<Duration>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(super) enum ProbePair {
    Drawing { group: MenuGroup, class: MenuGroup },
    Switching { group: MenuGroup },
}

enum_with_values! {
    #[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
    enum Side {
        Split,
        Full,
    }

    const ALL;
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct PairFrame {
    pair: ProbePair,
    side: Side,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum FrameKind {
    Clear,
    Pair(PairFrame),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct ProbeFrame {
    kind: FrameKind,
    size: ProbeSize,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum MeasureStep {
    Clear,
    Pair(PairFrame),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum ClearingState {
    Warming,
    FirstSample,
    SecondSample(Duration),
}

struct SizingWorkload {
    scene: ProbeScene,
    representative: PairFrame,
    current_size: ProbeSize,
    peak_size: ProbeSize,
    peak_time: Duration,
    rechecking: bool,
}

struct MeasuringState {
    target_time: Duration,
    sizes: HashMap<ProbeScene, ProbeSize>,
    schedule: Vec<MeasureStep>,
    next: usize,
    clear_stats: ClearStats,
    stats: HashMap<ProbePair, QuadStats>,
}

enum Phase {
    Clearing(ClearingState),
    Warming {
        clear_time: Duration,
        schedule: Vec<PairFrame>,
        next: usize,
        fastest: HashMap<ProbeScene, (PairFrame, Duration)>,
    },
    Sizing {
        target_time: Duration,
        sizes: HashMap<ProbeScene, ProbeSize>,
        queue: VecDeque<SizingWorkload>,
        active: SizingWorkload,
    },
    Measuring(MeasuringState),
    Done,
}

pub(super) struct Probing {
    clock_floor: Duration,
    phase: Phase,
}

impl ProbePair {
    pub(super) fn every() -> impl Iterator<Item = Self> {
        let split = || (MenuGroup::ALL.into_iter()).filter(|&group| group != MenuGroup::Full);
        let drawing = split().flat_map(move |group| {
            (MenuGroup::ALL.into_iter())
                .filter(move |class| group.group().serves(class.group().features()))
                .map(move |class| Self::Drawing { group, class })
        });
        let only_the_full_group_serves = Self::Drawing {
            group: MenuGroup::Full,
            class: MenuGroup::Full,
        };
        (drawing.chain(iter::once(only_the_full_group_serves)))
            .chain(split().map(|group| Self::Switching { group }))
    }

    const fn scene(self) -> ProbeScene {
        match self {
            Self::Drawing { class, .. } => ProbeScene::Class(class),
            Self::Switching { group } => ProbeScene::Staircase(group),
        }
    }

    fn partition(self, side: Side) -> Partition {
        let group = match self {
            Self::Drawing { group, .. } | Self::Switching { group } => group,
        };
        match side {
            Side::Split => Partition::of(MenuGroups::new([group]), |menu, _needs| {
                Some(u128::from(menu != group))
            }),
            Side::Full => Partition::full(),
        }
    }
}

impl ProbeFrame {
    const fn clear() -> Self {
        Self {
            kind: FrameKind::Clear,
            size: ProbeSize::initial_for(ProbeScene::Clear),
        }
    }

    const fn pair(frame: PairFrame, size: ProbeSize) -> Self {
        Self {
            kind: FrameKind::Pair(frame),
            size,
        }
    }

    pub(super) const fn scene(self) -> ProbeScene {
        match self.kind {
            FrameKind::Clear => ProbeScene::Clear,
            FrameKind::Pair(frame) => frame.pair.scene(),
        }
    }

    pub(super) const fn size(self) -> ProbeSize {
        self.size
    }

    pub(super) fn partition(self) -> Partition {
        match self.kind {
            FrameKind::Clear => Partition::full(),
            FrameKind::Pair(frame) => frame.pair.partition(frame.side),
        }
    }
}

pub(super) fn all_probe_scenes() -> impl Iterator<Item = ProbeScene> {
    let classes = MenuGroup::ALL.into_iter().map(ProbeScene::Class);
    let staircases = (MenuGroup::ALL.into_iter())
        .filter(|&group| group != MenuGroup::Full)
        .map(ProbeScene::Staircase);
    classes.chain(staircases)
}

fn warm_up() -> Vec<PairFrame> {
    (ProbePair::every())
        .flat_map(|pair| Side::ALL.map(|side| PairFrame { pair, side }))
        .collect()
}

fn round_schedule(
    include_clear: bool,
    pairs: impl IntoIterator<Item = ProbePair>,
) -> Vec<MeasureStep> {
    let clear = include_clear.then_some(MeasureStep::Clear).into_iter();
    let quads = (pairs.into_iter()).flat_map(|pair| {
        [Side::Split, Side::Full, Side::Full, Side::Split]
            .map(|side| MeasureStep::Pair(PairFrame { pair, side }))
    });
    clear.chain(quads).collect()
}

fn work_of(scene: ProbeScene, size: ProbeSize) -> u64 {
    match scene {
        ProbeScene::Class(_) => size.class_pixels(),
        ProbeScene::Clear | ProbeScene::Staircase(_) => u64::from(size.layers),
    }
}

fn hit_plateau(workload: &SizingWorkload) -> bool {
    let ratio = 100 / CostTable::COST_SAVINGS_PERCENT;
    u128::from(work_of(workload.scene, workload.current_size))
        >= u128::from(work_of(workload.scene, workload.peak_size)) * ratio
}

fn start_measuring(target_time: Duration, sizes: HashMap<ProbeScene, ProbeSize>) -> Phase {
    Phase::Measuring(MeasuringState {
        target_time,
        sizes,
        schedule: round_schedule(true, ProbePair::every()),
        next: 0,
        clear_stats: ClearStats::default(),
        stats: HashMap::new(),
    })
}

fn step_sizing(
    active: &mut SizingWorkload,
    timing: FrameTiming,
    target_time: Duration,
) -> Result<Option<ProbeSize>, ProbeFailure> {
    let work_ratio = u128::from(work_of(active.scene, active.current_size))
        / u128::from(work_of(active.scene, active.peak_size)).max(1);
    let spike_limit = active
        .peak_time
        .as_nanos()
        .saturating_mul(work_ratio.saturating_mul(2));
    if !active.rechecking && !active.peak_time.is_zero() && timing.gpu.as_nanos() > spike_limit {
        active.rechecking = true;
        return Ok(None);
    }
    active.rechecking = false;
    if timing.gpu >= target_time {
        return Ok(Some(active.current_size));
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
            Ok(Some(active.peak_size))
        };
    }
    if let Some(next_size) = active.current_size.grown() {
        active.current_size = next_size;
        return Ok(None);
    }
    if active.peak_time.is_zero() {
        return Err(ProbeFailure::ZeroFrameTime);
    }
    Ok(Some(active.peak_size))
}

impl MeasuringState {
    fn record(&mut self, timing: FrameTiming) -> Result<Option<CostTable>, ProbeFailure> {
        let Some(&step) = self.schedule.get(self.next) else {
            return Ok(None);
        };
        self.next += 1;
        match step {
            MeasureStep::Clear => self.clear_stats.record(timing.gpu),
            MeasureStep::Pair(frame) => {
                if timing.gpu.is_zero() {
                    return Err(ProbeFailure::ZeroFrameTime);
                }
                self.stats
                    .entry(frame.pair)
                    .or_default()
                    .record(frame.side, timing.gpu)?;
            }
        }
        if self.next == self.schedule.len() {
            let needs_clear = !self.clear_stats.is_converged(self.target_time);
            let unconverged: Vec<_> = ProbePair::every()
                .filter(|pair| !self.stats.get(pair).is_some_and(QuadStats::is_converged))
                .collect();
            if !needs_clear && unconverged.is_empty() {
                return build_cost_table(&self.sizes, &self.clear_stats, &self.stats).map(Some);
            }
            self.schedule = round_schedule(needs_clear, unconverged);
            self.next = 0;
        }
        Ok(None)
    }
}

impl Probing {
    pub(super) fn clock_floor_ticks() -> Result<u64, TryFromIntError> {
        u64::try_from(10 * (100 / CostTable::COST_SAVINGS_PERCENT))
    }

    pub(super) fn new(clock_floor: Duration) -> Self {
        Self {
            clock_floor: clock_floor.max(Duration::from_nanos(1)),
            phase: Phase::Clearing(ClearingState::Warming),
        }
    }

    pub(super) fn next_frame(&self) -> Option<ProbeFrame> {
        match &self.phase {
            Phase::Clearing(_) => Some(ProbeFrame::clear()),
            Phase::Warming { schedule, next, .. } => schedule
                .get(*next)
                .copied()
                .map(|frame| ProbeFrame::pair(frame, ProbeSize::initial_for(frame.pair.scene()))),
            Phase::Sizing { active, .. } => {
                Some(ProbeFrame::pair(active.representative, active.current_size))
            }
            Phase::Measuring(measuring) => match measuring.schedule.get(measuring.next).copied()? {
                MeasureStep::Clear => Some(ProbeFrame::clear()),
                MeasureStep::Pair(frame) => {
                    let size = measuring.sizes.get(&frame.pair.scene()).copied()?;
                    Some(ProbeFrame::pair(frame, size))
                }
            },
            Phase::Done => None,
        }
    }

    pub(super) fn record(
        &mut self,
        timing: FrameTiming,
    ) -> Result<Option<CostTable>, ProbeFailure> {
        match &mut self.phase {
            Phase::Clearing(state) => {
                match *state {
                    ClearingState::Warming => *state = ClearingState::FirstSample,
                    ClearingState::FirstSample => *state = ClearingState::SecondSample(timing.gpu),
                    ClearingState::SecondSample(first) => {
                        self.phase = Phase::Warming {
                            clear_time: first.min(timing.gpu),
                            schedule: warm_up(),
                            next: 0,
                            fastest: HashMap::new(),
                        };
                    }
                }
                Ok(None)
            }
            Phase::Warming {
                clear_time,
                schedule,
                next,
                fastest,
            } => {
                let Some(&frame) = schedule.get(*next) else {
                    return Ok(None);
                };
                *next += 1;
                let scene = frame.pair.scene();
                let should_replace = fastest
                    .get(&scene)
                    .is_none_or(|&(_, best)| timing.gpu < best);
                if should_replace {
                    fastest.extend([(scene, (frame, timing.gpu))]);
                }
                if *next == schedule.len() {
                    let clear_time = *clear_time;
                    let fastest = mem::take(fastest);
                    self.finish_warming(clear_time, &fastest)?;
                }
                Ok(None)
            }
            Phase::Sizing {
                target_time,
                sizes,
                queue,
                active,
            } => {
                if let Some(chosen) = step_sizing(active, timing, *target_time)? {
                    sizes.extend([(active.scene, chosen)]);
                    if let Some(next_workload) = queue.pop_front() {
                        *active = next_workload;
                    } else {
                        let target_time = *target_time;
                        let sizes = mem::take(sizes);
                        self.phase = start_measuring(target_time, sizes);
                    }
                }
                Ok(None)
            }
            Phase::Measuring(measuring) => {
                let table = measuring.record(timing)?;
                if table.is_some() {
                    self.phase = Phase::Done;
                }
                Ok(table)
            }
            Phase::Done => Ok(None),
        }
    }

    fn finish_warming(
        &mut self,
        clear_time: Duration,
        fastest: &HashMap<ProbeScene, (PairFrame, Duration)>,
    ) -> Result<(), ProbeFailure> {
        let target_time = clear_time.saturating_mul(2).max(self.clock_floor);
        let mut sizes = HashMap::new();
        let mut queue = VecDeque::new();
        for scene in all_probe_scenes() {
            let &(representative, warm_time) =
                fastest.get(&scene).ok_or(ProbeFailure::MissingSamples)?;
            let initial = ProbeSize::initial_for(scene);
            sizes.extend([(scene, initial)]);
            if warm_time < target_time
                && let Some(next_size) = initial.grown()
            {
                queue.push_back(SizingWorkload {
                    scene,
                    representative,
                    current_size: next_size,
                    peak_size: initial,
                    peak_time: warm_time,
                    rechecking: false,
                });
            }
        }
        self.phase = match queue.pop_front() {
            Some(active) => Phase::Sizing {
                target_time,
                sizes,
                queue,
                active,
            },
            None => start_measuring(target_time, sizes),
        };
        Ok(())
    }
}

#[cfg(test)]
mod tests;
