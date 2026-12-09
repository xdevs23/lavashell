// SPDX-License-Identifier: GPL-3.0-only
use crate::{FormatId, PointerDevice, TransferReadEnd, TransferWriteEnd};
use lavashell_actor::{Merge, MergeEffect};
use lavashell_core::geometry::Point;
use lavashell_core::surface::SurfaceId;
use lavashell_core::transfer::{
    Cancellation, DragAction, DragActions, DragOfferInfo, DropAcceptance, TransferId,
};
use lavashell_error_chain::next_step::{NamesNextStep, NextStep};
use std::io;

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct DragDevice(pub u64);

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct DragSourceId(pub u64);

#[derive(Clone, Copy, Debug, PartialEq, Eq, thiserror::Error)]
pub enum DragRefusal {
    #[error("the host system does not offer drag and drop")]
    Unavailable,
    #[error("the host system cannot report the end of a drag")]
    CompletionUnavailable,
    #[error("the pointer of the drag disappeared")]
    InputDeviceGone,
    #[error("the drag needs a press of the primary button")]
    NoPress,
    #[error("the surface of the drag closed")]
    SurfaceClosed,
    #[error("the host system takes none of the formats of the drag")]
    NoHostFormat,
    #[error("the host system performs none of the actions of the drag")]
    NoHostAction,
    #[error("the data of the drag could not be carried to the host system")]
    TransferToHostFailed,
    #[error("the host system refused to start the drag")]
    HostRefused,
    #[error("the drag has no image to show under the pointer")]
    EmptyDragImage,
    #[error("the host system failed to start the drag")]
    HostFailed,
}

impl NamesNextStep for DragRefusal {
    fn next_step(&self) -> NextStep {
        match self {
            Self::Unavailable
            | Self::CompletionUnavailable
            | Self::NoHostFormat
            | Self::NoHostAction => NextStep::UseSupportingPlatform,
            Self::InputDeviceGone | Self::SurfaceClosed | Self::EmptyDragImage => {
                NextStep::RepeatTheTransfer
            }
            Self::NoPress | Self::HostRefused | Self::HostFailed => NextStep::ReportTheFailure,
            Self::TransferToHostFailed => NextStep::FreeSystemResources,
        }
    }
}

#[derive(Debug, thiserror::Error)]
pub enum DragReceiveRefusal {
    #[error("the platform does not know the dropped drag")]
    UnknownOffer,
    #[error("the dropped data does not have the format")]
    NoFormat,
    #[error("the pipe could not be made")]
    Pipe(#[source] io::Error),
}

impl NamesNextStep for DragReceiveRefusal {
    fn next_step(&self) -> NextStep {
        match self {
            Self::UnknownOffer | Self::NoFormat => NextStep::ReportTheFailure,
            Self::Pipe(_) => NextStep::FreeSystemResources,
        }
    }
}

#[derive(Debug)]
pub enum DragTargetEvent {
    Enter {
        device: DragDevice,
        offer: DragOfferInfo,
    },
    Motion(TransferId, Point),
    ActionsChanged(TransferId, DragActions),
    ActionSelected(TransferId, Option<DragAction>),
    Leave(TransferId),
    Drop(TransferId),
    ReceiveStarted(TransferId, Result<TransferReadEnd, DragReceiveRefusal>),
    Cancelled(TransferId),
}

impl Merge for DragTargetEvent {
    type Key = TransferId;

    fn effect(&self) -> MergeEffect<TransferId> {
        match self {
            Self::Motion(drag, _) => MergeEffect::Overwrites(*drag),
            _ => MergeEffect::Appends,
        }
    }
}

#[derive(Debug)]
pub enum DragTargetRequest {
    Answer(TransferId, Option<DropAcceptance>),
    Receive(TransferId, FormatId),
    Finish(TransferId),
    Release(TransferId),
}

#[derive(Debug)]
pub enum DragSourceRequest {
    Start {
        drag: DragSourceId,
        pointer: PointerDevice,
        surface: SurfaceId,
        formats: Vec<FormatId>,
        actions: DragActions,
    },
    Cancel(DragSourceId),
}

#[derive(Debug)]
pub enum DragSourceEvent {
    Started(DragSourceId, Result<DragDevice, DragRefusal>),
    Send {
        drag: DragSourceId,
        format: FormatId,
        pipe: io::Result<TransferWriteEnd>,
        local: Option<TransferId>,
    },
    ActionSelected(DragSourceId, Option<DragAction>),
    Finished(DragSourceId),
    Cancelled(DragSourceId, Cancellation),
}
