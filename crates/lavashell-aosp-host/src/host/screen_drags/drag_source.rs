// SPDX-License-Identifier: GPL-3.0-only
#![forbid(unsafe_code)]
use super::HOST_ACTION;
use crate::drag::{DragControl, DragStartId, DragStartOutcome};
use crate::host::AospReports;
use crate::host::clip_transfers::{SentTextFailure, read_sent_text};
use crate::host::pipes::{DrainedBytes, HostPipes, PipeError};
use crate::native_api::NativeApi;
use lavashell_core::transfer::Cancellation;
use lavashell_error_chain::message_chain;
use lavashell_platform::{DragDevice, DragRefusal, DragSourceEvent, DragSourceId};

pub(super) struct SourceDrag {
    id: DragSourceId,
    stage: SourceStage,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum SourceStage {
    Draining,
    Starting,
    Started,
    Dragging,
}

impl SourceDrag {
    pub(super) fn draining(id: DragSourceId) -> Self {
        Self {
            id,
            stage: SourceStage::Draining,
        }
    }

    pub(super) fn id(&self) -> DragSourceId {
        self.id
    }

    pub(super) fn is_draining(&self, id: DragSourceId) -> bool {
        self.id == id && self.stage == SourceStage::Draining
    }

    pub(super) fn start_drained<P: NativeApi>(
        self,
        drained: DrainedBytes,
        control: &dyn DragControl,
        reports: &AospReports<P>,
    ) -> Option<Self> {
        if self.stage != SourceStage::Draining {
            return Some(self);
        }
        match read_sent_text(drained) {
            Ok(text) => {
                control.start_drag(DragStartId::of(self.id), text);
                Some(self.entering(SourceStage::Starting))
            }
            Err(failure) => {
                let refusal = match failure {
                    SentTextFailure::Drain(_) => DragRefusal::TransferToHostFailed,
                    SentTextFailure::NotUtf8(_) => DragRefusal::NoHostFormat,
                };
                log::warn!("{}", message_chain(failure));
                reports.report(DragSourceEvent::Started(self.id, Err(refusal)));
                None
            }
        }
    }

    pub(super) fn report_started<P: NativeApi>(
        self,
        id: DragStartId,
        outcome: DragStartOutcome,
        device: DragDevice,
        reports: &AospReports<P>,
    ) -> Option<Self> {
        if self.stage != SourceStage::Starting || id != DragStartId::of(self.id) {
            return Some(self);
        }
        let started = start_result(outcome, device);
        let is_started = started.is_ok();
        reports.report(DragSourceEvent::Started(self.id, started));
        is_started.then(|| self.entering(SourceStage::Started))
    }

    pub(super) fn take_system_drag(self) -> Self {
        match self.stage {
            SourceStage::Started => self.entering(SourceStage::Dragging),
            SourceStage::Draining | SourceStage::Starting | SourceStage::Dragging => self,
        }
    }

    pub(super) fn end<P: NativeApi>(self, dropped: bool, reports: &AospReports<P>) -> Option<Self> {
        if self.stage != SourceStage::Dragging {
            return Some(self);
        }
        if dropped {
            reports.report(DragSourceEvent::ActionSelected(self.id, Some(HOST_ACTION)));
            reports.report(DragSourceEvent::Finished(self.id));
        } else {
            reports.report(DragSourceEvent::Cancelled(
                self.id,
                Cancellation::SourceCancelled,
            ));
        }
        None
    }

    pub(super) fn stop(
        self,
        control: &dyn DragControl,
        pipes: &mut HostPipes<DragSourceId>,
    ) -> Result<(), PipeError> {
        match self.stage {
            SourceStage::Draining => pipes.cancel_drain(self.id),
            SourceStage::Starting | SourceStage::Started | SourceStage::Dragging => {
                control.cancel_drag();
                Ok(())
            }
        }
    }

    fn entering(self, stage: SourceStage) -> Self {
        Self { stage, ..self }
    }
}

fn start_result(outcome: DragStartOutcome, device: DragDevice) -> Result<DragDevice, DragRefusal> {
    match outcome {
        DragStartOutcome::Started => Ok(device),
        DragStartOutcome::SystemRefused => Err(DragRefusal::HostRefused),
        DragStartOutcome::EmptyShadow => Err(DragRefusal::EmptyDragImage),
        DragStartOutcome::CallFailed => Err(DragRefusal::HostFailed),
    }
}
