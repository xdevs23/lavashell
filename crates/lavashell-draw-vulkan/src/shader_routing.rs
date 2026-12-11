// SPDX-License-Identifier: GPL-3.0-only
mod probe_link;

use crate::pipeline_compiler::AsyncCompiler;
use crate::pipelines::{PipelineKey, Pipelines, TargetFormat};
use crate::shader_calibration::{CalibrationKey, ProbeReply, ProbeRequest, StoredCalibration};
use lavashell_draw_gpu::{CostTable, PieceRouting, WorkloadTracker};
use lavashell_draw_shaders::Partition;
use lavashell_vulkan::{MeasuredShaderCalibration, ShaderProbes};
use probe_link::ProbeLink;
use std::collections::{HashMap, HashSet};
use std::sync::Arc;
use std::time::Duration;

const FRAMES_BETWEEN_EVALUATIONS: u32 = 120;

pub(crate) struct ShaderRouting {
    partition: Arc<Partition>,
    compiler: Option<AsyncCompiler>,
    calibration: Option<Calibration>,
}

pub(crate) struct CalibrationStore {
    key: CalibrationKey,
    measured: MeasuredShaderCalibration,
}

struct Calibration {
    store: CalibrationStore,
    state: CalibrationState,
    workloads: HashMap<TargetFormat, WorkloadTracker>,
    app_frame_pace: AppFramePace,
    frames_since_evaluation: u32,
}

#[derive(Default)]
struct AppFramePace {
    since_last_tick: Option<Duration>,
    last_sent: Option<Duration>,
}

enum CalibrationState {
    BeforeAFinishedFrame,
    Probing(ProbeLink),
    Calibrated {
        link: Option<ProbeLink>,
        costs: CostTable,
        pending_prebuild: Option<HashSet<PipelineKey>>,
    },
}

#[derive(Clone, Copy)]
struct FrameProgress {
    evaluates: bool,
    finished_a_frame: bool,
}

impl AppFramePace {
    fn record(&mut self, samples: &[Duration]) {
        for &duration in samples {
            if duration.is_zero() {
                continue;
            }
            self.since_last_tick = Some(match self.since_last_tick {
                Some(best) => best.min(duration),
                None => duration,
            });
        }
    }

    const fn take_for_tick(&mut self) -> Option<Duration> {
        if let Some(fresh) = self.since_last_tick.take() {
            self.last_sent = Some(fresh);
        }
        self.last_sent
    }

    const fn clear(&mut self) {
        self.since_last_tick = None;
        self.last_sent = None;
    }
}

impl CalibrationStore {
    pub(crate) const fn new(key: CalibrationKey, measured: MeasuredShaderCalibration) -> Self {
        Self { key, measured }
    }

    fn restore(&self, stored: Option<&[u8]>) -> Option<StoredCalibration> {
        match StoredCalibration::decode(stored?, &self.key) {
            Ok(restored) => Some(restored),
            Err(defect) => {
                log::info!(
                    "the draw backend does not route by the stored shader calibration, since it \
                     does not apply: {defect}"
                );
                None
            }
        }
    }

    fn publish(&self, costs: &CostTable, partition: &Partition) {
        match StoredCalibration::encode(costs, partition.members(), &self.key) {
            Ok(record) => self.measured.publish(record),
            Err(failure) => log::warn!(
                "the draw backend does not keep its shader calibration for the next start, since \
                 a measured time is beyond the range of the record; the cause: {failure}"
            ),
        }
    }
}

impl ShaderRouting {
    pub(crate) const fn fixed(partition: Arc<Partition>) -> Self {
        Self {
            partition,
            compiler: None,
            calibration: None,
        }
    }

    pub(crate) fn asynchronous(partition: Arc<Partition>) -> Self {
        Self {
            partition,
            compiler: Some(AsyncCompiler::new()),
            calibration: None,
        }
    }

    pub(crate) fn calibrating(
        store: CalibrationStore,
        stored: Option<&[u8]>,
        probes: ShaderProbes,
    ) -> Self {
        let restored = store.restore(stored);
        let partition = Arc::new((restored.as_ref()).map_or_else(
            Partition::specialized,
            |StoredCalibration { costs, members }| costs.partition(*members),
        ));
        let calibration = match (restored, probes) {
            (_, ShaderProbes::Forbidden) => None,
            (Some(StoredCalibration { costs, .. }), ShaderProbes::Allowed) => Some(Calibration {
                store,
                state: CalibrationState::Calibrated {
                    link: None,
                    costs,
                    pending_prebuild: None,
                },
                workloads: HashMap::new(),
                app_frame_pace: AppFramePace::default(),
                frames_since_evaluation: 0,
            }),
            (None, ShaderProbes::Allowed) => Some(Calibration {
                store,
                state: CalibrationState::BeforeAFinishedFrame,
                workloads: HashMap::new(),
                app_frame_pace: AppFramePace::default(),
                frames_since_evaluation: 0,
            }),
        };
        Self {
            partition,
            compiler: Some(AsyncCompiler::new()),
            calibration,
        }
    }

    pub(crate) const fn compiles_asynchronously(&self) -> bool {
        self.compiler.is_some()
    }

    pub(crate) const fn observes_app_frame_gpu(&self) -> bool {
        match &self.calibration {
            Some(calibration) => matches!(
                calibration.state,
                CalibrationState::BeforeAFinishedFrame | CalibrationState::Probing(_)
            ),
            None => false,
        }
    }

    pub(crate) fn route_by(&mut self, partition: Arc<Partition>) {
        self.partition = partition;
    }

    pub(crate) fn pieces(&mut self, target_format: TargetFormat) -> PieceRouting<'_> {
        let workload = (self.calibration.as_mut())
            .map(|calibration| calibration.workloads.entry(target_format).or_default());
        PieceRouting {
            partition: &self.partition,
            workload,
        }
    }

    pub(crate) fn start_frame(&mut self, pipelines: &mut Pipelines) {
        self.compiler =
            (self.compiler.take()).and_then(|compiler| compiler.adopt_replies(pipelines));
        self.calibration = (self.calibration.take())
            .and_then(|calibration| calibration.take_replies(pipelines, &mut self.partition));
    }

    pub(crate) fn request_compile(&mut self, pipelines: &Pipelines, keys: Vec<PipelineKey>) {
        let pending_prebuild = (self.calibration.as_ref()).and_then(Calibration::pending_prebuild);
        let keys = match pending_prebuild {
            Some(pending) => keys
                .into_iter()
                .filter(|key| !pending.contains(key))
                .collect(),
            None => keys,
        };
        self.compiler =
            (self.compiler.take()).and_then(|compiler| compiler.request(pipelines, keys));
    }

    pub(crate) fn frame_submitted(
        &mut self,
        pipelines: &Pipelines,
        finished_a_frame: bool,
        app_frame_gpu: &[Duration],
    ) {
        let compiler = self.compiler.as_ref();
        self.calibration = (self.calibration.take()).and_then(|calibration| {
            calibration.request(
                pipelines,
                &self.partition,
                compiler,
                finished_a_frame,
                app_frame_gpu,
            )
        });
    }
}

impl Calibration {
    const fn pending_prebuild(&self) -> Option<&HashSet<PipelineKey>> {
        match &self.state {
            CalibrationState::Calibrated {
                pending_prebuild, ..
            } => pending_prebuild.as_ref(),
            CalibrationState::BeforeAFinishedFrame | CalibrationState::Probing(_) => None,
        }
    }

    fn take_replies(
        mut self,
        pipelines: &mut Pipelines,
        partition: &mut Arc<Partition>,
    ) -> Option<Self> {
        let (state, changed) = self.state.take_replies(pipelines, partition)?;
        if let CalibrationState::Calibrated { costs, .. } = &state {
            self.app_frame_pace.clear();
            if changed {
                self.store.publish(costs, partition);
            }
        }
        Some(Self { state, ..self })
    }

    fn request(
        mut self,
        pipelines: &Pipelines,
        partition: &Partition,
        compiler: Option<&AsyncCompiler>,
        finished_a_frame: bool,
        app_frame_gpu: &[Duration],
    ) -> Option<Self> {
        if matches!(
            self.state,
            CalibrationState::BeforeAFinishedFrame | CalibrationState::Probing(_)
        ) {
            self.app_frame_pace.record(app_frame_gpu);
        }
        self.frames_since_evaluation += 1;
        let evaluates = self.frames_since_evaluation >= FRAMES_BETWEEN_EVALUATIONS;
        let progress = FrameProgress {
            evaluates,
            finished_a_frame,
        };
        let state = (self.state).request(
            pipelines,
            partition,
            &self.workloads,
            compiler,
            progress,
            &mut self.app_frame_pace,
        )?;
        if evaluates {
            self.frames_since_evaluation = 0;
            for tracker in self.workloads.values_mut() {
                tracker.restart();
            }
        }
        Some(Self { state, ..self })
    }
}

impl CalibrationState {
    fn take_replies(
        self,
        pipelines: &mut Pipelines,
        partition: &mut Arc<Partition>,
    ) -> Option<(Self, bool)> {
        let (mut link, mut costs, mut pending_prebuild) = match self {
            Self::BeforeAFinishedFrame | Self::Calibrated { link: None, .. } => {
                return Some((self, false));
            }
            Self::Probing(link) => (link, None, None),
            Self::Calibrated {
                link: Some(link),
                costs,
                pending_prebuild,
            } => (link, Some(costs), pending_prebuild),
        };
        let Ok(replies) = link.replies.take_arrived() else {
            link.stop();
            return None;
        };
        let changed = !replies.is_empty();
        for reply in replies {
            match reply {
                ProbeReply::Calibrated(measured) => {
                    link.keep_built_pipelines();
                    costs = Some(measured);
                }
                ProbeReply::Prebuilt {
                    partition: cheaper,
                    pipelines: prebuilt,
                } => {
                    link.keep_built_pipelines();
                    pipelines.adopt(prebuilt);
                    *partition = cheaper;
                    pending_prebuild = None;
                }
            }
        }
        let state = match costs {
            Some(costs) => Self::Calibrated {
                link: Some(link),
                costs,
                pending_prebuild,
            },
            None => Self::Probing(link),
        };
        Some((state, changed))
    }

    fn request(
        self,
        pipelines: &Pipelines,
        partition: &Partition,
        workloads: &HashMap<TargetFormat, WorkloadTracker>,
        compiler: Option<&AsyncCompiler>,
        progress: FrameProgress,
        app_frame_pace: &mut AppFramePace,
    ) -> Option<Self> {
        let compiling = compiler.is_some_and(AsyncCompiler::has_in_flight);
        match self {
            Self::BeforeAFinishedFrame if progress.finished_a_frame => {
                let link = ProbeLink::start(pipelines)?;
                if compiling {
                    Some(Self::Probing(link))
                } else {
                    link.send(
                        ProbeRequest::Tick {
                            app_frame_gpu: app_frame_pace.take_for_tick(),
                        },
                        Self::Probing,
                    )
                }
            }
            Self::Probing(link) => {
                if compiling {
                    Some(Self::Probing(link))
                } else {
                    link.send(
                        ProbeRequest::Tick {
                            app_frame_gpu: app_frame_pace.take_for_tick(),
                        },
                        Self::Probing,
                    )
                }
            }
            Self::Calibrated {
                link,
                costs,
                pending_prebuild: None,
            } if progress.evaluates => {
                let mut combined = WorkloadTracker::default();
                for workload in workloads.values() {
                    combined.merge_counts(workload);
                }
                let Some(cheaper) = costs.cheaper_partition(partition, &combined) else {
                    return Some(Self::Calibrated {
                        link,
                        costs,
                        pending_prebuild: None,
                    });
                };
                let mut seen = HashSet::new();
                let keys: Vec<PipelineKey> = (workloads.iter())
                    .flat_map(|(&format, workload)| {
                        let cheaper = &cheaper;
                        workload.drawn().map(move |drawn| {
                            let group = cheaper.group_of(drawn.needs);
                            PipelineKey::Draw(drawn.brushing, drawn.route, group, format)
                        })
                    })
                    .filter(|key| {
                        !pipelines.is_built(*key)
                            && !compiler.is_some_and(|pending| pending.is_in_flight(*key))
                            && seen.insert(*key)
                    })
                    .collect();
                let prebuild = ProbeRequest::Prebuild {
                    partition: Arc::new(cheaper),
                    keys,
                };
                let link = link.or_else(|| ProbeLink::start(pipelines))?;
                link.send(prebuild, |link| Self::Calibrated {
                    link: Some(link),
                    costs,
                    pending_prebuild: Some(seen),
                })
            }
            Self::BeforeAFinishedFrame | Self::Calibrated { .. } => Some(self),
        }
    }
}

#[cfg(test)]
mod tests;
