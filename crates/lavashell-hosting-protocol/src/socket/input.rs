// SPDX-License-Identifier: GPL-3.0-only

use super::MOST_ATTACHMENTS_PER_SEND;
use crate::StreamDirection;
use rustix::net::{RecvAncillaryBuffer, RecvAncillaryMessage, RecvFlags, ReturnFlags, recvmsg};
use std::cmp::Ordering;
use std::collections::VecDeque;
use std::io::{self, BufRead, IoSliceMut, Read};
use std::marker::PhantomData;
use std::mem::{self, MaybeUninit};
use std::os::fd::OwnedFd;
use std::os::unix::net::UnixStream;

pub struct AttachedInput<Direction> {
    stream: UnixStream,
    received: Vec<u8>,
    filled: usize,
    read_from: usize,
    consumed: usize,
    arrivals: VecDeque<ArrivedAttachments>,
    state: InputState,
    direction: PhantomData<Direction>,
}

#[derive(Clone, Copy)]
enum InputState {
    Reading(FramesRead),
    Failed(InputFailure),
}

#[derive(Clone, Copy)]
enum FramesRead {
    Hellos,
    Messages,
}

impl FramesRead {
    const fn most_attachments<Direction: StreamDirection>(self) -> usize {
        match self {
            Self::Hellos => 0,
            Self::Messages => Direction::MOST_ATTACHMENTS_PER_FRAME,
        }
    }
}

struct ArrivedAttachments {
    attachments: Vec<OwnedFd>,
    byte_end: usize,
}

impl<Direction: StreamDirection> AttachedInput<Direction> {
    #[must_use]
    pub fn new(stream: UnixStream) -> Self {
        Self {
            stream,
            received: vec![0],
            filled: 0,
            read_from: 0,
            consumed: 0,
            arrivals: VecDeque::new(),
            state: InputState::Reading(FramesRead::Hellos),
            direction: PhantomData,
        }
    }

    pub(crate) fn begin_messages(&mut self) {
        let InputState::Reading(FramesRead::Hellos) = self.state else {
            return;
        };
        let left_over = match self.take_consumed_arrivals().len() {
            0 => Ok(()),
            count => Err(AttachmentsUnmatched::Unclaimed { count }),
        };
        if self.latch(left_over).is_ok() {
            self.state = InputState::Reading(FramesRead::Messages);
        }
    }

    pub(crate) fn claim(&mut self, named: usize) -> Result<Vec<OwnedFd>, AttachmentsUnmatched> {
        let claimed = self.take_consumed_arrivals();
        let arrived = claimed.len();
        let matched = match arrived.cmp(&named) {
            Ordering::Less => Err(AttachmentsUnmatched::Missing { named, arrived }),
            Ordering::Greater => Err(AttachmentsUnmatched::Extra { named, arrived }),
            Ordering::Equal => Ok(claimed),
        };
        self.latch(matched)
    }

    fn take_consumed_arrivals(&mut self) -> Vec<OwnedFd> {
        let consumed = mem::take(&mut self.consumed);
        let mut taken = Vec::new();
        while let Some(arrival) =
            (self.arrivals).pop_front_if(|arrival| arrival.byte_end <= consumed)
        {
            taken.extend(arrival.attachments);
        }
        for arrival in &mut self.arrivals {
            arrival.byte_end -= consumed;
        }
        taken
    }

    fn latch<T, Failure: Copy + Into<InputFailure>>(
        &mut self,
        result: Result<T, Failure>,
    ) -> Result<T, Failure> {
        if let Err(failure) = &result {
            self.received = Vec::new();
            self.filled = 0;
            self.read_from = 0;
            self.arrivals.clear();
            self.state = InputState::Failed((*failure).into());
        }
        result
    }

    fn receive(&mut self, frames: FramesRead) -> io::Result<()> {
        let buffered = (self.arrivals.iter())
            .map(|arrival| arrival.attachments.len())
            .sum();
        self.latch(refuse_more_than(
            frames.most_attachments::<Direction>(),
            buffered,
        ))?;
        let mut space =
            [MaybeUninit::uninit(); rustix::cmsg_space!(ScmRights(MOST_ATTACHMENTS_PER_SEND))];
        let mut control = RecvAncillaryBuffer::new(&mut space);
        let message = recvmsg(
            &self.stream,
            &mut [IoSliceMut::new(&mut self.received)],
            &mut control,
            RecvFlags::CMSG_CLOEXEC,
        )?;
        let attachments = self.latch(take_attachments::<Direction>(&mut control, message.flags))?;
        self.filled = message.bytes;
        self.read_from = 0;
        if !attachments.is_empty() {
            self.arrivals.push_back(ArrivedAttachments {
                attachments,
                byte_end: self.consumed + message.bytes,
            });
        }
        if message.bytes == self.received.len() {
            self.received.resize(message.bytes * 2, 0);
        }
        Ok(())
    }
}

fn take_attachments<Direction: StreamDirection>(
    control: &mut RecvAncillaryBuffer<'_>,
    flags: ReturnFlags,
) -> Result<Vec<OwnedFd>, InputFailure> {
    if flags.contains(ReturnFlags::CTRUNC) {
        return Err(AncillaryUnreadable::Truncated.into());
    }
    let mut attachments = Vec::new();
    for message in control.drain() {
        match message {
            RecvAncillaryMessage::ScmRights(received) => attachments.extend(received),
            _ => return Err(AncillaryUnreadable::NotAttachments.into()),
        }
    }
    refuse_more_than(Direction::MOST_ATTACHMENTS_PER_FRAME, attachments.len())?;
    Ok(attachments)
}

fn refuse_more_than(most: usize, arrived: usize) -> Result<(), AttachmentsUnmatched> {
    if arrived > most {
        Err(AttachmentsUnmatched::MoreThanAFrameCarries { most, arrived })
    } else {
        Ok(())
    }
}

impl<Direction: StreamDirection> Read for AttachedInput<Direction> {
    fn read(&mut self, buffer: &mut [u8]) -> io::Result<usize> {
        let count = self.fill_buf()?.read(buffer)?;
        self.consume(count);
        Ok(count)
    }
}

impl<Direction: StreamDirection> BufRead for AttachedInput<Direction> {
    fn fill_buf(&mut self) -> io::Result<&[u8]> {
        let frames = match self.state {
            InputState::Reading(frames) => frames,
            InputState::Failed(failure) => return Err(failure.into()),
        };
        if self.read_from == self.filled {
            self.receive(frames)?;
        }
        Ok(&self.received[self.read_from..self.filled])
    }

    fn consume(&mut self, amount: usize) {
        let amount = amount.min(self.filled - self.read_from);
        self.read_from += amount;
        self.consumed += amount;
    }
}

#[derive(Clone, Copy)]
pub(crate) enum InputFailure {
    Ancillary(AncillaryUnreadable),
    Attachments(AttachmentsUnmatched),
}

impl InputFailure {
    pub(crate) fn carried_by(error: &io::Error) -> Option<Self> {
        let carried = error.get_ref()?;
        (carried.downcast_ref().copied().map(Self::Ancillary))
            .or_else(|| carried.downcast_ref().copied().map(Self::Attachments))
    }
}

impl From<AncillaryUnreadable> for InputFailure {
    fn from(unreadable: AncillaryUnreadable) -> Self {
        Self::Ancillary(unreadable)
    }
}

impl From<AttachmentsUnmatched> for InputFailure {
    fn from(unmatched: AttachmentsUnmatched) -> Self {
        Self::Attachments(unmatched)
    }
}

impl From<InputFailure> for io::Error {
    fn from(failure: InputFailure) -> Self {
        match failure {
            InputFailure::Ancillary(unreadable) => {
                Self::new(io::ErrorKind::InvalidData, unreadable)
            }
            InputFailure::Attachments(unmatched) => {
                Self::new(io::ErrorKind::InvalidData, unmatched)
            }
        }
    }
}

impl From<AttachmentsUnmatched> for io::Error {
    fn from(unmatched: AttachmentsUnmatched) -> Self {
        InputFailure::from(unmatched).into()
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, thiserror::Error)]
pub enum AncillaryUnreadable {
    #[error("the kernel cut off ancillary data that did not fit the receive buffer")]
    Truncated,
    #[error("ancillary data other than attachments arrived")]
    NotAttachments,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, thiserror::Error)]
pub enum AttachmentsUnmatched {
    #[error("a frame names {named} attachments, while {arrived} arrived with it")]
    Missing { named: usize, arrived: usize },
    #[error("a frame names {named} attachments, while {arrived} arrived with it")]
    Extra { named: usize, arrived: usize },
    #[error("{arrived} attachments arrived for one frame, while a frame carries at most {most}")]
    MoreThanAFrameCarries { most: usize, arrived: usize },
    #[error("{count} attachments arrived with bytes that no frame claims them for")]
    Unclaimed { count: usize },
}
