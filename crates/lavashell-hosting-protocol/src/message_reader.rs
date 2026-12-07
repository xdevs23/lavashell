// SPDX-License-Identifier: GPL-3.0-only

use crate::attachments::AttachmentSequence;
use crate::list_progress::ListProgress;
use crate::messages::GuestHead;
use crate::messages::list::ListHead;
use crate::{
    AccessibilityRevision, AgreedVersion, AttachmentOutOfOrder, BaseNotFinished, FieldsDecodeError,
    Frame, FrameReadError, FrameReader, GuestList, GuestRead, GuestToHost, HostMessage,
    HostToGuest, ListRead, ListRevision, ProtocolVersion, SceneRevision, StreamedList,
};
use serde::de::DeserializeOwned;
use std::io::BufRead;
use std::marker::PhantomData;

pub struct MessageReader<R, Direction> {
    frames: FrameReader<R>,
    version: AgreedVersion,
    position: Position,
    scene: ListProgress<SceneRevision>,
    accessibility: ListProgress<AccessibilityRevision>,
    attachments: AttachmentSequence,
    direction: PhantomData<Direction>,
}

#[derive(Clone, Copy)]
enum Position {
    BetweenMessages,
    InsideBatch(GuestList),
    Failed,
}

impl<R: BufRead, Direction> MessageReader<R, Direction> {
    pub fn new(frames: FrameReader<R>, version: AgreedVersion) -> Self {
        Self {
            frames,
            version,
            position: Position::BetweenMessages,
            scene: ListProgress::NoRevision,
            accessibility: ListProgress::NoRevision,
            attachments: AttachmentSequence::new(),
            direction: PhantomData,
        }
    }

    #[must_use]
    pub fn version(&self) -> ProtocolVersion {
        self.version.version()
    }

    pub(crate) fn frames_mut(&mut self) -> &mut FrameReader<R> {
        &mut self.frames
    }

    fn latch<T>(&mut self, read: Result<T, MessageReadError>) -> Result<T, MessageReadError> {
        if let Err(error) = &read
            && !error.waits_for_input()
        {
            self.position = Position::Failed;
        }
        read
    }

    fn read_head_frame<Head: DeserializeOwned>(
        &mut self,
    ) -> Result<Option<Head>, MessageReadError> {
        let version = self.version;
        match self.frames.read_frame()? {
            Some(Frame::Head(fields)) => Ok(Some(version.decode(fields)?)),
            Some(Frame::Element(_)) => Err(MessageReadError::ElementBetweenMessages),
            Some(Frame::End) => Err(MessageReadError::EndBetweenMessages),
            None => Ok(None),
        }
    }
}

impl<R: BufRead> MessageReader<R, GuestToHost> {
    pub fn read(&mut self) -> Result<Option<GuestRead>, MessageReadError> {
        let read = match self.position {
            Position::Failed => return Err(MessageReadError::AfterFailure),
            Position::BetweenMessages => self.read_guest_head(),
            Position::InsideBatch(GuestList::Scene) => self
                .read_batch_frame()
                .map(|read| Some(GuestRead::Scene(read))),
            Position::InsideBatch(GuestList::Accessibility) => self
                .read_batch_frame()
                .map(|read| Some(GuestRead::Accessibility(read))),
        };
        self.latch(read)
    }

    fn read_guest_head(&mut self) -> Result<Option<GuestRead>, MessageReadError> {
        Ok(match self.read_head_frame()? {
            None => None,
            Some(GuestHead::Message(message)) => {
                self.attachments = self.attachments.after(message.attachments())?;
                Some(GuestRead::Message(message))
            }
            Some(GuestHead::Scene(head)) => Some(GuestRead::Scene(follow_list_head(
                &mut self.scene,
                &mut self.position,
                head,
            )?)),
            Some(GuestHead::Accessibility(head)) => Some(GuestRead::Accessibility(
                follow_list_head(&mut self.accessibility, &mut self.position, head)?,
            )),
        })
    }

    fn read_batch_frame<Head: StreamedList>(&mut self) -> Result<ListRead<Head>, MessageReadError> {
        let version = self.version;
        match self.frames.read_frame()? {
            Some(Frame::Element(fields)) => Ok(ListRead::Element(version.decode(fields)?)),
            Some(Frame::End) => {
                self.position = Position::BetweenMessages;
                Ok(ListRead::BatchEnded)
            }
            Some(Frame::Head(_)) => Err(MessageReadError::HeadInsideList),
            None => Err(MessageReadError::EndedInsideList),
        }
    }
}

fn follow_list_head<Head: StreamedList>(
    progress: &mut ListProgress<Head::Revision>,
    position: &mut Position,
    head: ListHead<Head>,
) -> Result<ListRead<Head>, MessageReadError> {
    match head {
        ListHead::Opens(opened) => {
            (progress.admit(opened.base()))
                .map_err(|refused| MessageReadError::BaseNotFinished(refused.map(Into::into)))?;
            *progress = ListProgress::Unfinished(opened.revision());
            *position = Position::InsideBatch(Head::LIST);
            Ok(ListRead::Opened(opened))
        }
        ListHead::Continues(revision) => {
            require_open::<Head>(*progress, revision)?;
            *position = Position::InsideBatch(Head::LIST);
            Ok(ListRead::Continued(revision))
        }
        ListHead::Finished(revision) => {
            require_open::<Head>(*progress, revision)?;
            *progress = ListProgress::Finished(revision);
            Ok(ListRead::Finished(revision))
        }
    }
}

fn require_open<Head: StreamedList>(
    progress: ListProgress<Head::Revision>,
    revision: Head::Revision,
) -> Result<(), MessageReadError> {
    if progress == ListProgress::Unfinished(revision) {
        Ok(())
    } else {
        Err(MessageReadError::RevisionNotOpen { list: Head::LIST })
    }
}

impl<R: BufRead> MessageReader<R, HostToGuest> {
    pub fn read(&mut self) -> Result<Option<HostMessage>, MessageReadError> {
        if let Position::Failed = self.position {
            return Err(MessageReadError::AfterFailure);
        }
        let read = self.read_host_message();
        self.latch(read)
    }

    fn read_host_message(&mut self) -> Result<Option<HostMessage>, MessageReadError> {
        let message: Option<HostMessage> = self.read_head_frame()?;
        if let Some(message) = &message {
            self.attachments = self.attachments.after(message.attachments())?;
        }
        Ok(message)
    }
}

#[derive(Debug, PartialEq, thiserror::Error)]
pub enum MessageReadError {
    #[error("cannot read a frame of a message")]
    Frame(#[from] FrameReadError),
    #[error("cannot decode the fields of a message")]
    Fields(#[from] FieldsDecodeError),
    #[error("an element frame arrived between messages")]
    ElementBetweenMessages,
    #[error("an end frame arrived between messages")]
    EndBetweenMessages,
    #[error("a head frame arrived inside a list")]
    HeadInsideList,
    #[error("the stream ended inside a list")]
    EndedInsideList,
    #[error("a batch of the {list:?} list names a revision that is not open")]
    RevisionNotOpen { list: GuestList },
    #[error("a revision opens as an update of a revision that did not finish last")]
    BaseNotFinished(#[source] BaseNotFinished<ListRevision>),
    #[error("an attachment of a message breaks the order of attachments")]
    AttachmentOutOfOrder(#[from] AttachmentOutOfOrder),
    #[error("the stream failed before, so nothing more is read from it")]
    AfterFailure,
}

impl MessageReadError {
    #[must_use]
    pub fn waits_for_input(&self) -> bool {
        match self {
            Self::Frame(error) => error.waits_for_input(),
            Self::Fields(_)
            | Self::ElementBetweenMessages
            | Self::EndBetweenMessages
            | Self::HeadInsideList
            | Self::EndedInsideList
            | Self::RevisionNotOpen { .. }
            | Self::BaseNotFinished(_)
            | Self::AttachmentOutOfOrder(_)
            | Self::AfterFailure => false,
        }
    }
}
