// SPDX-License-Identifier: GPL-3.0-only
#![forbid(unsafe_code)]
use crate::clip::{ClipOffer, ClipReader};
use crate::input::PixelPosition;
use lavashell_platform::DragSourceId;

pub enum DragInput {
    Started(ClipOffer),
    Entered,
    Location(PixelPosition),
    Exited,
    Dropped(PixelPosition, Box<dyn ClipReader>),
    Ended { dropped: bool },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DragHandling {
    Handled,
    Unhandled,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct DragStartId(DragSourceId);

impl DragStartId {
    pub(crate) fn of(drag: DragSourceId) -> Self {
        Self(drag)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DragStartOutcome {
    Started,
    SystemRefused,
    EmptyShadow,
    CallFailed,
}

pub trait DragControl: Send {
    fn start_drag(&self, id: DragStartId, text: String);

    fn cancel_drag(&self);
}
