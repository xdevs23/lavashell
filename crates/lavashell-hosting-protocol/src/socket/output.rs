// SPDX-License-Identifier: GPL-3.0-only

use super::MOST_ATTACHMENTS_PER_SEND;
use rustix::io::Errno;
use rustix::net::{SendAncillaryBuffer, SendAncillaryMessage, SendFlags, sendmsg};
use std::collections::VecDeque;
use std::io::{self, IoSlice, Write};
use std::mem::{self, MaybeUninit};
use std::ops::Range;
use std::os::fd::{AsFd, BorrowedFd, OwnedFd};
use std::os::unix::net::UnixStream;

pub struct AttachedOutput {
    stream: UnixStream,
    queued: Vec<u8>,
    sent_from: usize,
    attachments: VecDeque<QueuedAttachments>,
    state: OutputState,
}

#[derive(Clone, Copy)]
enum OutputState {
    Sending,
    Broken,
}

struct QueuedAttachments {
    at: usize,
    frame_end: usize,
    attachments: Vec<OwnedFd>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SendProgress {
    AllSent,
    WaitsForWritable,
}

impl AttachedOutput {
    #[must_use]
    pub fn new(stream: UnixStream) -> Self {
        Self {
            stream,
            queued: Vec::new(),
            sent_from: 0,
            attachments: VecDeque::new(),
            state: OutputState::Sending,
        }
    }

    pub fn send(&mut self) -> Result<SendProgress, SocketSendError> {
        self.refuse_after_failure()?;
        let sent = self.send_queued();
        if sent.is_err() {
            self.state = OutputState::Broken;
        }
        sent
    }

    pub(crate) fn refuse_after_failure(&self) -> Result<(), SocketSendError> {
        match self.state {
            OutputState::Sending => Ok(()),
            OutputState::Broken => Err(SocketSendError::AfterFailure),
        }
    }

    pub(crate) fn queued_length(&self) -> usize {
        self.queued.len()
    }

    pub(crate) fn attach(&mut self, frame: Range<usize>, attachments: Vec<OwnedFd>) {
        let mut remaining = attachments.into_iter().peekable();
        let mut at = frame.start;
        while remaining.peek().is_some() {
            self.attachments.push_back(QueuedAttachments {
                at,
                frame_end: frame.end,
                attachments: remaining.by_ref().take(MOST_ATTACHMENTS_PER_SEND).collect(),
            });
            at += 1;
        }
    }

    fn send_queued(&mut self) -> Result<SendProgress, SocketSendError> {
        while self.sent_from < self.queued.len() {
            match self.send_next()? {
                Ok(0) => return Err(SocketSendError::Send(io::ErrorKind::WriteZero.into())),
                Ok(count) => self.advance(count),
                Err(Errno::INTR) => {}
                Err(Errno::AGAIN) => return Ok(SendProgress::WaitsForWritable),
                Err(error) => return Err(SocketSendError::Send(error.into())),
            }
        }
        Ok(SendProgress::AllSent)
    }

    fn send_next(&self) -> Result<rustix::io::Result<usize>, SocketSendError> {
        let (end, attachments) = match self.attachments.front() {
            Some(front) if front.at == self.sent_from => {
                let next_at = self.attachments.get(1).map(|next| next.at);
                let end = next_at.map_or(front.frame_end, |next_at| next_at.min(front.frame_end));
                (end, front.attachments.as_slice())
            }
            Some(front) => (front.at, [].as_slice()),
            None => (self.queued.len(), [].as_slice()),
        };
        let borrowed: Vec<BorrowedFd<'_>> = attachments.iter().map(AsFd::as_fd).collect();
        let mut space =
            [MaybeUninit::uninit(); rustix::cmsg_space!(ScmRights(MOST_ATTACHMENTS_PER_SEND))];
        let mut control = SendAncillaryBuffer::new(&mut space);
        if !borrowed.is_empty() && !control.push(SendAncillaryMessage::ScmRights(&borrowed)) {
            return Err(SocketSendError::AttachmentsExceedControlSpace {
                count: borrowed.len(),
            });
        }
        Ok(sendmsg(
            &self.stream,
            &[IoSlice::new(&self.queued[self.sent_from..end])],
            &mut control,
            SendFlags::NOSIGNAL,
        ))
    }

    fn advance(&mut self, count: usize) {
        let sent_from = self.sent_from;
        drop(self.attachments.pop_front_if(|front| front.at == sent_from));
        self.sent_from += count;
        if self.sent_from >= self.queued.len() - self.sent_from {
            self.drop_sent();
        }
    }

    fn drop_sent(&mut self) {
        let sent = mem::take(&mut self.sent_from);
        for queued in &mut self.attachments {
            queued.at -= sent;
            queued.frame_end -= sent;
        }
        self.queued.copy_within(sent.., 0);
        self.queued.truncate(self.queued.len() - sent);
    }
}

impl Write for AttachedOutput {
    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        self.queued.extend_from_slice(bytes);
        Ok(bytes.len())
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

#[derive(Debug, thiserror::Error)]
pub enum SocketSendError {
    #[error("cannot send queued frames to the socket")]
    Send(#[source] io::Error),
    #[error("{count} attachments do not fit the ancillary space of one send")]
    AttachmentsExceedControlSpace { count: usize },
    #[error("sending failed before, so nothing more is sent to the socket")]
    AfterFailure,
}
