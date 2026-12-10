// SPDX-License-Identifier: GPL-3.0-only
use super::ProbeFailure;
use crate::shader_calibration::probe_scenes::{
    PredictedProbeTime, ProbeFit, ProbeScene, ProbeSize,
};
use lavashell_draw_gpu::CostTable;
use lavashell_draw_shaders::{MenuGroup, MenuGroups, Partition};
use lavashell_enum_values::FlagSet;
use lavashell_enum_values::enum_with_values;
use std::collections::HashMap;
use std::iter;
use std::num::{NonZeroU64, TryFromIntError};
use std::time::Duration;

pub(super) const COMPILE_BUDGET: Duration = Duration::from_secs(4);
pub(super) const GPU_BUDGET: Duration = Duration::from_secs(1);
pub(super) const MEASURED_ROUNDS: u32 = 3;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
enum ProbePair {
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

#[derive(Clone, Copy, Debug)]
pub(super) struct ProbeFrame {
    pair: ProbePair,
    side: Side,
}

enum Phase {
    Warming,
    Measuring(ProbeSize),
}

pub(super) struct Probing {
    phase: Phase,
    schedule: Vec<ProbeFrame>,
    next: usize,
    samples: HashMap<(ProbePair, Side), Vec<Duration>>,
    gpu_spent: Duration,
}

impl ProbePair {
    fn every() -> impl Iterator<Item = Self> {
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

fn warm_up() -> Vec<ProbeFrame> {
    (ProbePair::every())
        .flat_map(|pair| Side::ALL.map(|side| ProbeFrame { pair, side }))
        .collect()
}

fn round() -> impl Iterator<Item = ProbeFrame> {
    (ProbePair::every()).flat_map(|pair| {
        [Side::Split, Side::Full, Side::Full, Side::Split].map(|side| ProbeFrame { pair, side })
    })
}

impl ProbeFrame {
    pub(super) const fn scene(self) -> ProbeScene {
        self.pair.scene()
    }

    pub(super) fn partition(self) -> Partition {
        self.pair.partition(self.side)
    }
}

fn mean(samples: &[Duration]) -> Result<Option<Duration>, TryFromIntError> {
    let count = u32::try_from(samples.len())?;
    Ok((count > 0).then(|| samples.iter().sum::<Duration>() / count))
}

fn nanos(time: Duration) -> Result<i128, TryFromIntError> {
    i128::try_from(time.as_nanos())
}

impl Probing {
    pub(super) fn new() -> Self {
        Self {
            phase: Phase::Warming,
            schedule: warm_up(),
            next: 0,
            samples: HashMap::new(),
            gpu_spent: Duration::ZERO,
        }
    }

    pub(super) fn next_frame(&self) -> Option<ProbeFrame> {
        self.schedule.get(self.next).copied()
    }

    pub(super) fn record(
        &mut self,
        time: Duration,
        building: Duration,
    ) -> Result<Option<CostTable>, ProbeFailure> {
        let Some(frame) = self.next_frame() else {
            return Ok(None);
        };
        if time.is_zero() {
            return Err(ProbeFailure::ZeroFrameTime);
        }
        self.next += 1;
        self.gpu_spent += time;
        let samples = self.samples.entry((frame.pair, frame.side)).or_default();
        samples.push(time);
        if building > COMPILE_BUDGET {
            return Err(ProbeFailure::CompileBudget { spent: building });
        }
        let over_budget = self.gpu_spent > GPU_BUDGET;
        let slow_frame = time > GPU_BUDGET / MEASURED_ROUNDS;
        let finished_schedule = self.next == self.schedule.len();
        match self.phase {
            Phase::Warming => {
                if over_budget {
                    return Err(ProbeFailure::GpuBudget {
                        spent: self.gpu_spent,
                    });
                }
                if slow_frame {
                    return Err(ProbeFailure::FrameBeyondRoundBudget { spent: time });
                }
                if finished_schedule {
                    self.measure().map(|()| None)
                } else {
                    Ok(None)
                }
            }
            Phase::Measuring(_) => {
                if self.completed_rounds() == 0 {
                    if over_budget {
                        return Err(ProbeFailure::GpuBudget {
                            spent: self.gpu_spent,
                        });
                    }
                    if slow_frame {
                        return Err(ProbeFailure::FrameBeyondRoundBudget { spent: time });
                    }
                }
                if over_budget || slow_frame || finished_schedule {
                    self.cost_table().map(Some)
                } else {
                    Ok(None)
                }
            }
        }
    }

    pub(super) const fn size(&self) -> ProbeSize {
        match self.phase {
            Phase::Warming => ProbeSize::WARMING,
            Phase::Measuring(size) => size,
        }
    }

    fn measure(&mut self) -> Result<(), ProbeFailure> {
        let schedule: Vec<_> = (0..MEASURED_ROUNDS).flat_map(|_round| round()).collect();
        let left = GPU_BUDGET
            .checked_sub(self.gpu_spent)
            .ok_or(ProbeFailure::GpuBudget {
                spent: self.gpu_spent,
            })?;
        let warmed = |frame: &ProbeFrame| {
            (self.samples.get(&(frame.pair, frame.side)))
                .and_then(|samples| samples.last().copied())
                .ok_or(ProbeFailure::MissingSamples)
        };
        let rounds = (schedule.iter()).try_fold(
            PredictedProbeTime {
                classes_at_warming: Duration::ZERO,
                staircases_per_layer: Duration::ZERO,
                slowest_class_at_warming: Duration::ZERO,
                slowest_staircase_per_layer: Duration::ZERO,
            },
            |so_far, frame| {
                let time = warmed(frame)?;
                Ok::<_, ProbeFailure>(match frame.pair {
                    ProbePair::Drawing { .. } => PredictedProbeTime {
                        classes_at_warming: so_far.classes_at_warming + time,
                        slowest_class_at_warming: so_far.slowest_class_at_warming.max(time),
                        ..so_far
                    },
                    ProbePair::Switching { .. } => PredictedProbeTime {
                        staircases_per_layer: so_far.staircases_per_layer + time,
                        slowest_staircase_per_layer: so_far.slowest_staircase_per_layer.max(time),
                        ..so_far
                    },
                })
            },
        )?;
        let one_round = PredictedProbeTime {
            classes_at_warming: rounds.classes_at_warming / MEASURED_ROUNDS,
            staircases_per_layer: rounds.staircases_per_layer / MEASURED_ROUNDS,
            ..rounds
        };
        let frame_budget = left / u32::try_from(Self::frames_per_round())?;
        let fitted = match ProbeSize::within(left, frame_budget, rounds)? {
            fit @ (ProbeFit::Size(_) | ProbeFit::SingleFrameExceedsBudget) => fit,
            ProbeFit::StaircasesExceedBudget | ProbeFit::ClassesExceedBudget => {
                ProbeSize::within(left, frame_budget, one_round)?
            }
        };
        let size = match fitted {
            ProbeFit::Size(size) => size,
            ProbeFit::StaircasesExceedBudget => {
                return Err(ProbeFailure::RoundBeyondBudget {
                    staircases: one_round.staircases_per_layer,
                    left,
                });
            }
            ProbeFit::ClassesExceedBudget => {
                return Err(ProbeFailure::ClassesBeyondBudget {
                    classes: one_round.classes_at_warming,
                    staircases: one_round.staircases_per_layer,
                    left,
                });
            }
            ProbeFit::SingleFrameExceedsBudget => {
                return Err(ProbeFailure::FrameBeyondBudget {
                    slowest_class: rounds.slowest_class_at_warming,
                    slowest_staircase: rounds.slowest_staircase_per_layer,
                    frame_budget,
                });
            }
        };
        self.phase = Phase::Measuring(size);
        self.schedule = schedule;
        self.next = 0;
        self.samples.clear();
        Ok(())
    }

    fn frames_per_round() -> usize {
        round().count()
    }

    fn completed_rounds(&self) -> usize {
        self.next / Self::frames_per_round()
    }

    fn mean_of(&self, pair: ProbePair, side: Side) -> Result<Duration, ProbeFailure> {
        let kept = self.completed_rounds() * 2;
        let samples = self
            .samples
            .get(&(pair, side))
            .map_or(&[][..], Vec::as_slice);
        mean(&samples[..kept.min(samples.len())])?.ok_or(ProbeFailure::MissingSamples)
    }

    fn cost_table(&self) -> Result<CostTable, ProbeFailure> {
        let size = self.size();
        let probe_pixels = NonZeroU64::try_from(size.class_pixels())?;
        let mut table = CostTable::new(probe_pixels);
        let mut full_by_class: HashMap<MenuGroup, Vec<Duration>> = HashMap::new();
        for pair in ProbePair::every() {
            if let ProbePair::Drawing { group, class } = pair {
                table.set_drawing(group, class, self.mean_of(pair, Side::Split)?);
                let full = self.mean_of(pair, Side::Full)?;
                full_by_class.entry(class).or_default().push(full);
            }
        }
        for (class, times) in &full_by_class {
            let full = mean(times)?.ok_or(ProbeFailure::MissingSamples)?;
            table.set_drawing(MenuGroup::Full, *class, full);
        }
        let class_pixels = i128::from(size.staircase_class_pixels());
        let switches = i128::from(size.staircase_switches().max(1));
        for pair in ProbePair::every() {
            let ProbePair::Switching { group } = pair else {
                continue;
            };
            let drawn = |by: MenuGroup| {
                table
                    .drawing_of(by, group)
                    .ok_or(ProbeFailure::MissingSamples)
            };
            let pixel_delta = class_pixels
                * (nanos(drawn(group)?)? - nanos(drawn(MenuGroup::Full)?)?)
                / i128::from(probe_pixels.get());
            let alternating = nanos(self.mean_of(pair, Side::Split)?)?;
            let together = nanos(self.mean_of(pair, Side::Full)?)?;
            let per_switch = ((alternating - together - pixel_delta) / switches).max(0);
            table.set_switching(group, Duration::from_nanos(u64::try_from(per_switch)?));
        }
        Ok(table)
    }
}

#[cfg(test)]
mod tests;
