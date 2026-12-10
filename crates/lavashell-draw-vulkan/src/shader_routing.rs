// SPDX-License-Identifier: GPL-3.0-only
use crate::VulkanDrawBackend;
use crate::pipelines::{PipelineKey, Pipelines, TargetFormat};
use crate::shader_calibration::{
    CalibrationKey, ProbeReply, ProbeRequest, ProbeWorker, StoredCalibration,
};
use lavashell_actor::{Handle, Receiver, Sender, mailbox, spawn};
use lavashell_draw::DrawError;
use lavashell_draw_gpu::{CostTable, PieceRouting, WorkloadTracker};
use lavashell_draw_shaders::Partition;
use lavashell_error_chain::message_chain;
use lavashell_vulkan::{CopiedPipelineCache, MeasuredShaderCalibration, ShaderProbes};
use std::collections::HashMap;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

const FRAMES_BETWEEN_EVALUATIONS: u32 = 120;

pub(crate) struct ShaderRouting {
    partition: Arc<Partition>,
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
    frames_since_evaluation: u32,
}

enum CalibrationState {
    BeforeAFinishedFrame,
    Probing(ProbeLink),
    Calibrated {
        link: Option<ProbeLink>,
        costs: CostTable,
        awaits_prebuilt: bool,
    },
}

#[derive(Clone, Copy)]
struct FrameProgress {
    evaluates: bool,
    finished_a_frame: bool,
}

struct ProbeLink {
    cancelled: Arc<AtomicBool>,
    built_pipelines: CopiedPipelineCache,
    requests: Option<Sender<ProbeRequest>>,
    replies: Receiver<ProbeReply>,
    handle: Option<Handle<ProbeWorker>>,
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
        let state = match (restored, probes) {
            (_, ShaderProbes::Forbidden) => return Self::fixed(partition),
            (Some(StoredCalibration { costs, .. }), ShaderProbes::Allowed) => {
                CalibrationState::Calibrated {
                    link: None,
                    costs,
                    awaits_prebuilt: false,
                }
            }
            (None, ShaderProbes::Allowed) => CalibrationState::BeforeAFinishedFrame,
        };
        Self {
            partition,
            calibration: Some(Calibration {
                store,
                state,
                workloads: HashMap::new(),
                frames_since_evaluation: 0,
            }),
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
        self.calibration = (self.calibration.take())
            .and_then(|calibration| calibration.take_replies(pipelines, &mut self.partition));
    }

    pub(crate) fn frame_submitted(&mut self, pipelines: &Pipelines, finished_a_frame: bool) {
        self.calibration = (self.calibration.take()).and_then(|calibration| {
            calibration.request(pipelines, &self.partition, finished_a_frame)
        });
    }
}

impl Calibration {
    fn take_replies(
        self,
        pipelines: &mut Pipelines,
        partition: &mut Arc<Partition>,
    ) -> Option<Self> {
        let (state, changed) = self.state.take_replies(pipelines, partition)?;
        if let (true, CalibrationState::Calibrated { costs, .. }) = (changed, &state) {
            self.store.publish(costs, partition);
        }
        Some(Self { state, ..self })
    }

    fn request(
        mut self,
        pipelines: &Pipelines,
        partition: &Partition,
        finished_a_frame: bool,
    ) -> Option<Self> {
        self.frames_since_evaluation += 1;
        let evaluates = self.frames_since_evaluation >= FRAMES_BETWEEN_EVALUATIONS;
        let progress = FrameProgress {
            evaluates,
            finished_a_frame,
        };
        let state = (self.state).request(pipelines, partition, &self.workloads, progress)?;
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
        let (mut link, mut costs, mut awaits_prebuilt) = match self {
            Self::BeforeAFinishedFrame | Self::Calibrated { link: None, .. } => {
                return Some((self, false));
            }
            Self::Probing(link) => (link, None, false),
            Self::Calibrated {
                link: Some(link),
                costs,
                awaits_prebuilt,
            } => (link, Some(costs), awaits_prebuilt),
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
                    awaits_prebuilt = false;
                }
            }
        }
        let state = match costs {
            Some(costs) => Self::Calibrated {
                link: Some(link),
                costs,
                awaits_prebuilt,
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
        progress: FrameProgress,
    ) -> Option<Self> {
        match self {
            Self::BeforeAFinishedFrame if progress.finished_a_frame => {
                ProbeLink::start(pipelines)?.send(ProbeRequest::Tick, Self::Probing)
            }
            Self::Probing(link) => link.send(ProbeRequest::Tick, Self::Probing),
            Self::Calibrated {
                link,
                costs,
                awaits_prebuilt: false,
            } if progress.evaluates => {
                let mut combined = WorkloadTracker::default();
                for workload in workloads.values() {
                    combined.merge_counts(workload);
                }
                let Some(cheaper) = costs.cheaper_partition(partition, &combined) else {
                    return Some(Self::Calibrated {
                        link,
                        costs,
                        awaits_prebuilt: false,
                    });
                };
                let keys = (workloads.iter())
                    .flat_map(|(&format, workload)| {
                        let cheaper = &cheaper;
                        workload.drawn().map(move |drawn| {
                            let group = cheaper.group_of(drawn.needs);
                            PipelineKey::Draw(drawn.brushing, drawn.route, group, format)
                        })
                    })
                    .filter(|key| !pipelines.is_built(*key))
                    .collect();
                let prebuild = ProbeRequest::Prebuild {
                    partition: Arc::new(cheaper),
                    keys,
                };
                let link = link.or_else(|| ProbeLink::start(pipelines))?;
                link.send(prebuild, |link| Self::Calibrated {
                    link: Some(link),
                    costs,
                    awaits_prebuilt: true,
                })
            }
            Self::BeforeAFinishedFrame | Self::Calibrated { .. } => Some(self),
        }
    }
}

impl ProbeLink {
    fn start(pipelines: &Pipelines) -> Option<Self> {
        let (requests, inbox) = mailbox();
        let (replies_to, replies) = mailbox();
        let built_pipelines = match pipelines.cache().copied() {
            Ok(copied) => copied,
            Err(failure) => {
                log::warn!(
                    "the draw backend keeps its current shader groups, since the pipeline cache \
                     for calibrating its shader groups cannot be created; the cause: {}",
                    message_chain(&failure)
                );
                return None;
            }
        };
        let shared = pipelines.sharing_shapes(built_pipelines.cache());
        let cancelled = Arc::new(AtomicBool::new(false));
        let worker_cancelled = Arc::clone(&cancelled);
        let started = spawn("lavashell-shader-probes", inbox, move || {
            let backend = VulkanDrawBackend::probing(shared).map_err(DrawError::from)?;
            ProbeWorker::start(backend, replies_to, worker_cancelled)
        });
        match started {
            Ok(handle) => Some(Self {
                cancelled,
                built_pipelines,
                requests: Some(requests),
                replies,
                handle: Some(handle),
            }),
            Err(failure) => {
                log::warn!(
                    "the draw backend keeps its current shader groups, since the thread that \
                     calibrates its shader groups cannot start; the cause: {}",
                    message_chain(&failure)
                );
                None
            }
        }
    }

    fn send(
        self,
        request: ProbeRequest,
        sent: impl FnOnce(Self) -> CalibrationState,
    ) -> Option<CalibrationState> {
        let delivered =
            (self.requests.as_ref()).is_some_and(|requests| requests.push(request).is_ok());
        if delivered {
            Some(sent(self))
        } else {
            self.stop();
            None
        }
    }

    fn keep_built_pipelines(&mut self) {
        if let Err(failure) = self.built_pipelines.merge_into_original() {
            log::warn!(
                "the draw backend does not keep the pipelines built for its shader groups in its \
                 pipeline cache; the cause: {}",
                message_chain(&failure)
            );
        }
    }

    fn stop(mut self) {
        self.join();
    }

    fn join(&mut self) {
        drop(self.requests.take());
        let Some(handle) = self.handle.take() else {
            return;
        };
        if let Err(failure) = handle.join() {
            log::warn!(
                "the draw backend keeps its current shader groups, since calibrating them \
                 failed; the cause: {}",
                message_chain(&failure)
            );
        }
    }
}

impl Drop for ProbeLink {
    fn drop(&mut self) {
        self.cancelled.store(true, Ordering::Release);
        self.join();
    }
}

#[cfg(test)]
mod tests;
