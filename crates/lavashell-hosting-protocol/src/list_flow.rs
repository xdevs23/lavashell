// SPDX-License-Identifier: GPL-3.0-only

use crate::list_progress::ListProgress;
use crate::messages::GuestHead;
use crate::messages::list::ListHead;
use crate::{
    AccessibilityChange, AccessibilityHead, BaseNotFinished, FrameWriteError, GuestToHost,
    MessageWriter, SceneElement, SceneHead, StreamedList,
};
use std::io::Write;
use std::iter::Peekable;

pub struct ListFlow<Head: StreamedList, Elements: Iterator<Item = Head::Element>> {
    into_guest_head: fn(ListHead<Head>) -> GuestHead,
    pulled: u32,
    seen: ListProgress<Head::Revision>,
    flowing: Option<FlowingRevision<Head, Elements>>,
}

struct FlowingRevision<Head, Elements: Iterator> {
    head: Head,
    elements: Peekable<Elements>,
    sent: u32,
    opened: bool,
}

impl<Elements: Iterator<Item = SceneElement>> ListFlow<SceneHead, Elements> {
    #[must_use]
    pub fn scene() -> Self {
        Self::new(GuestHead::Scene)
    }
}

impl<Elements: Iterator<Item = AccessibilityChange>> ListFlow<AccessibilityHead, Elements> {
    #[must_use]
    pub fn accessibility() -> Self {
        Self::new(GuestHead::Accessibility)
    }
}

impl<Head: StreamedList, Elements: Iterator<Item = Head::Element>> ListFlow<Head, Elements> {
    const fn new(into_guest_head: fn(ListHead<Head>) -> GuestHead) -> Self {
        Self {
            into_guest_head,
            pulled: 0,
            seen: ListProgress::NoRevision,
            flowing: None,
        }
    }

    pub fn pull(&mut self, count: u32) {
        self.pulled = count;
    }

    #[must_use]
    pub fn has_unsent_revision(&self) -> bool {
        self.flowing.is_some()
    }

    pub fn replace(
        &mut self,
        head: Head,
        elements: Elements,
    ) -> Result<(), BaseNotFinished<Head::Revision>> {
        self.seen.admit(head.base())?;
        self.flowing = Some(FlowingRevision {
            head,
            elements: elements.peekable(),
            sent: 0,
            opened: false,
        });
        Ok(())
    }

    pub fn write_to<W: Write>(
        &mut self,
        writer: &mut MessageWriter<W, GuestToHost>,
    ) -> Result<(), FrameWriteError> {
        let Some(revision) = &mut self.flowing else {
            return Ok(());
        };
        if revision.sent >= self.pulled {
            return Ok(());
        }
        match revision.write_batch(writer, self.pulled, self.into_guest_head, &mut self.seen) {
            Ok(BatchOutcome::RevisionContinues) => Ok(()),
            Ok(BatchOutcome::RevisionFinished) => {
                self.flowing = None;
                Ok(())
            }
            Err(error) => {
                self.flowing = None;
                Err(error)
            }
        }
    }
}

enum BatchOutcome {
    RevisionContinues,
    RevisionFinished,
}

impl<Head: StreamedList, Elements: Iterator<Item = Head::Element>> FlowingRevision<Head, Elements> {
    fn write_batch<W: Write>(
        &mut self,
        writer: &mut MessageWriter<W, GuestToHost>,
        pulled: u32,
        into_guest_head: fn(ListHead<Head>) -> GuestHead,
        seen: &mut ListProgress<Head::Revision>,
    ) -> Result<BatchOutcome, FrameWriteError> {
        let first = (self.elements.next())
            .map(|element| writer.encode_element::<Head>(&element))
            .transpose()?;
        let batch_head = if self.opened {
            ListHead::Continues(self.head.revision())
        } else {
            ListHead::Opens(self.head)
        };
        writer.write_list_head(batch_head, into_guest_head)?;
        self.opened = true;
        *seen = ListProgress::Unfinished(self.head.revision());
        if let Some(encoded) = first {
            writer.write_element(encoded)?;
            self.sent += 1;
        }
        while self.sent < pulled
            && let Some(element) = self.elements.next()
        {
            let encoded = (writer.encode_element::<Head>(&element))
                .or_else(|refused| writer.write_batch_end().and(Err(refused)))?;
            writer.write_element(encoded)?;
            self.sent += 1;
        }
        writer.write_batch_end()?;
        if self.elements.peek().is_some() {
            return Ok(BatchOutcome::RevisionContinues);
        }
        writer.write_list_head(ListHead::Finished(self.head.revision()), into_guest_head)?;
        *seen = ListProgress::Finished(self.head.revision());
        Ok(BatchOutcome::RevisionFinished)
    }
}
