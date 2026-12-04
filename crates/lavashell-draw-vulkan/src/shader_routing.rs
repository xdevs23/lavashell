// SPDX-License-Identifier: GPL-3.0-only
use crate::VulkanDrawBackend;
use crate::packing::PieceRouting;
use crate::pipelines::{PipelineKey, Pipelines};
use crate::shader_calibration::{CostTable, ProbeReply, ProbeRequest, ProbeWorker};
use crate::shader_groups::Partition;
use crate::workload::WorkloadTracker;
use lavashell_actor::{Handle, Receiver, Sender, mailbox, spawn};
use lavashell_error_chain::message_chain;
use lavashell_vulkan::CopiedPipelineCache;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

const FRAMES_BETWEEN_EVALUATIONS: u32 = 120;

pub(crate) struct ShaderRouting {
    partition: Arc<Partition>,
    calibration: Option<Calibration>,
}

struct Calibration {
    state: CalibrationState,
    workload: WorkloadTracker,
    frames_since_evaluation: u32,
}

enum CalibrationState {
    BeforeTheFirstFrame,
    Probing(ProbeLink),
    Calibrated {
        link: ProbeLink,
        costs: CostTable,
        awaits_prebuilt: bool,
    },
}

struct ProbeLink {
    cancelled: Arc<AtomicBool>,
    built_pipelines: CopiedPipelineCache,
    requests: Option<Sender<ProbeRequest>>,
    replies: Receiver<ProbeReply>,
    handle: Option<Handle<ProbeWorker>>,
}

impl ShaderRouting {
    pub(crate) const fn fixed(partition: Arc<Partition>) -> Self {
        Self {
            partition,
            calibration: None,
        }
    }

    pub(crate) fn calibrating() -> Self {
        Self {
            partition: Arc::new(Partition::full()),
            calibration: Some(Calibration {
                state: CalibrationState::BeforeTheFirstFrame,
                workload: WorkloadTracker::default(),
                frames_since_evaluation: 0,
            }),
        }
    }

    pub(crate) fn route_by(&mut self, partition: Arc<Partition>) {
        self.partition = partition;
    }

    pub(crate) fn pieces(&mut self) -> PieceRouting<'_> {
        PieceRouting {
            partition: &self.partition,
            workload: (self.calibration.as_mut()).map(|calibration| &mut calibration.workload),
        }
    }

    pub(crate) fn start_frame(&mut self, pipelines: &mut Pipelines) {
        self.calibration = (self.calibration.take())
            .and_then(|calibration| calibration.take_replies(pipelines, &mut self.partition));
    }

    pub(crate) fn frame_submitted(&mut self, pipelines: &Pipelines) {
        self.calibration = (self.calibration.take())
            .and_then(|calibration| calibration.request(pipelines, &self.partition));
    }
}

impl Calibration {
    fn take_replies(
        self,
        pipelines: &mut Pipelines,
        partition: &mut Arc<Partition>,
    ) -> Option<Self> {
        let state = self.state.take_replies(pipelines, partition)?;
        Some(Self { state, ..self })
    }

    fn request(mut self, pipelines: &Pipelines, partition: &Partition) -> Option<Self> {
        self.frames_since_evaluation += 1;
        let evaluates = self.frames_since_evaluation >= FRAMES_BETWEEN_EVALUATIONS;
        let state = (self.state).request(pipelines, partition, &self.workload, evaluates)?;
        if evaluates {
            self.frames_since_evaluation = 0;
            self.workload.restart();
        }
        Some(Self { state, ..self })
    }
}

impl CalibrationState {
    fn take_replies(
        self,
        pipelines: &mut Pipelines,
        partition: &mut Arc<Partition>,
    ) -> Option<Self> {
        let (mut link, mut costs, mut awaits_prebuilt) = match self {
            Self::BeforeTheFirstFrame => return Some(self),
            Self::Probing(link) => (link, None, false),
            Self::Calibrated {
                link,
                costs,
                awaits_prebuilt,
            } => (link, Some(costs), awaits_prebuilt),
        };
        let Ok(replies) = link.replies.take_arrived() else {
            link.stop();
            return None;
        };
        for reply in replies {
            match reply {
                ProbeReply::Calibrated(measured) => costs = Some(measured),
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
        Some(match costs {
            Some(costs) => Self::Calibrated {
                link,
                costs,
                awaits_prebuilt,
            },
            None => Self::Probing(link),
        })
    }

    fn request(
        self,
        pipelines: &Pipelines,
        partition: &Partition,
        workload: &WorkloadTracker,
        evaluates: bool,
    ) -> Option<Self> {
        match self {
            Self::BeforeTheFirstFrame => {
                ProbeLink::start(pipelines)?.send(ProbeRequest::Tick, Self::Probing)
            }
            Self::Probing(link) => link.send(ProbeRequest::Tick, Self::Probing),
            Self::Calibrated {
                link,
                costs,
                awaits_prebuilt: false,
            } if evaluates => {
                let Some(cheaper) = costs.cheaper_partition(partition, workload) else {
                    return Some(Self::Calibrated {
                        link,
                        costs,
                        awaits_prebuilt: false,
                    });
                };
                let keys = (workload.drawn())
                    .map(|drawn| {
                        let group = cheaper.group_of(drawn.needs);
                        PipelineKey::Draw(drawn.brushing, drawn.route, group)
                    })
                    .filter(|key| !pipelines.is_built(*key))
                    .collect();
                let prebuild = ProbeRequest::Prebuild {
                    partition: Arc::new(cheaper),
                    keys,
                };
                link.send(prebuild, |link| Self::Calibrated {
                    link,
                    costs,
                    awaits_prebuilt: true,
                })
            }
            Self::Calibrated { .. } => Some(self),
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
                    "the draw backend keeps its full shaders, since the pipeline cache for \
                     calibrating its shader groups cannot be created; the cause: {}",
                    message_chain(&failure)
                );
                return None;
            }
        };
        let shared = pipelines.sharing_shapes(built_pipelines.cache());
        let cancelled = Arc::new(AtomicBool::new(false));
        let worker_cancelled = Arc::clone(&cancelled);
        let started = spawn("lavashell-shader-probes", inbox, move || {
            let backend = VulkanDrawBackend::probing(shared);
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
                    "the draw backend keeps its full shaders, since the thread that calibrates \
                     its shader groups cannot start; the cause: {}",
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
