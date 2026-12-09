// SPDX-License-Identifier: GPL-3.0-only
use super::GuestError;
use lavashell_core::scene::tree::Change;
use lavashell_core::scene::{ChangeSink, SinkId};
use lavashell_hosting_protocol::{
    GuestToHost, ListFlow, SceneElement, SceneHead, SceneRevision, SendProgress, SocketWriteError,
    SocketWriter, UpdateBase,
};
use lavashell_ids::IdCounter;
use std::convert::Infallible;
use std::vec;

pub(super) struct SceneRevisions {
    flow: ListFlow<SceneHead, vec::IntoIter<SceneElement>>,
    numbers: IdCounter,
    shown_to: SinkId,
    unsent: Option<SceneRevision>,
    finished: Option<SceneRevision>,
}

pub(super) struct CollectedFrame {
    id: SinkId,
    restarted: bool,
    changes: Vec<Change>,
}

impl ChangeSink for CollectedFrame {
    type Error = Infallible;

    fn id(&self) -> SinkId {
        self.id.clone()
    }

    fn change(&mut self, change: Change) -> Result<(), Infallible> {
        self.changes.push(change);
        Ok(())
    }

    fn end_frame(&mut self) -> Result<(), Infallible> {
        Ok(())
    }

    fn restart(&mut self) -> Result<(), Infallible> {
        self.restarted = true;
        self.changes.clear();
        Ok(())
    }
}

impl SceneRevisions {
    pub(super) fn new() -> Self {
        Self {
            flow: ListFlow::scene(),
            numbers: IdCounter::default(),
            shown_to: SinkId::default(),
            unsent: None,
            finished: None,
        }
    }

    pub(super) fn ready_for_frame(&self) -> bool {
        !self.flow.has_unsent_revision()
    }

    pub(super) fn frame<Framing>(
        &mut self,
        frame: impl FnOnce(&mut CollectedFrame) -> Result<Framing, GuestError>,
    ) -> Result<Framing, GuestError> {
        if self.finished.is_none() {
            self.shown_to = SinkId::default();
        }
        let mut collected = CollectedFrame {
            id: self.shown_to.clone(),
            restarted: false,
            changes: Vec::new(),
        };
        let framed = frame(&mut collected)?;
        if collected.changes.is_empty() && !collected.restarted {
            return Ok(framed);
        }
        let base = match self.finished {
            Some(finished) if !collected.restarted => UpdateBase::Previous(finished),
            Some(_) | None => UpdateBase::Empty,
        };
        let revision = SceneRevision(self.numbers.next_id().map_err(GuestError::SceneRevisions)?);
        let elements: Vec<SceneElement> = (collected.changes.into_iter())
            .map(SceneElement::Change)
            .collect();
        (self.flow)
            .replace(SceneHead { revision, base }, elements.into_iter())
            .map_err(GuestError::SceneBase)?;
        self.unsent = Some(revision);
        Ok(framed)
    }

    pub(super) fn pull(&mut self, count: u32) {
        self.flow.pull(count);
    }

    pub(super) fn write_to(
        &mut self,
        writer: &mut SocketWriter<GuestToHost>,
    ) -> Result<SendProgress, SocketWriteError> {
        let sending = writer.write_list(&mut self.flow)?;
        if !self.flow.has_unsent_revision()
            && let Some(sent) = self.unsent.take()
        {
            self.finished = Some(sent);
        }
        Ok(sending)
    }
}
