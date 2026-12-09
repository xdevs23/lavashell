// SPDX-License-Identifier: GPL-3.0-only
use super::GuestError;
use super::scene_revisions::SceneRevisions;
use crate::host_facts::provide_host_facts;
use crate::socket_poll::{SocketReadiness, poll_through_interrupts, socket_interest};
use lavashell_core::frame::FrameTime;
use lavashell_core::geometry::Viewport;
use lavashell_core::input_method::TextSession;
use lavashell_core::view::{Cursor, ShownCursor, TextMeasurer, View, frame_into_at};
use lavashell_error_chain::message_chain;
use lavashell_hosting_protocol::{
    AttachedInput, AttachedOutput, ForwardedInput, FrameReader, FrameWriter, GuestHello, GuestList,
    GuestMessage, GuestToHost, HelloReader, HostMessage, HostToGuest, InputVerdict, ListPull,
    SendProgress, SocketReader, SocketWriter, TextInput,
};
use lavashell_ids::IdCounter;
use rustix::event::{PollFd, Timespec};
use std::os::unix::net::UnixStream;
use std::time::{Duration, Instant};

pub(super) struct GuestSession<M> {
    socket: UnixStream,
    reader: SocketReader<HostToGuest>,
    writer: SocketWriter<GuestToHost>,
    sending: SendProgress,
    view: View,
    measurer: M,
    viewport: Option<Viewport>,
    unframed_viewport: bool,
    scene: SceneRevisions,
    sent_cursor: Cursor,
    sent_text_session: Option<TextSession>,
    clock: Instant,
    frames: IdCounter,
    last_frame: Option<Duration>,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Flow {
    Serving,
    HostClosed,
}

impl<M: TextMeasurer> GuestSession<M> {
    pub(super) fn connect(socket: UnixStream, view: View, measurer: M) -> Result<Self, GuestError> {
        let mut output = AttachedOutput::new(socket.try_clone().map_err(GuestError::Duplicate)?);
        (GuestHello::CURRENT)
            .write_to(&mut FrameWriter::new(&mut output))
            .map_err(GuestError::Handshake)?;
        let sending = output.send().map_err(GuestError::SendHello)?;
        let input = AttachedInput::new(socket.try_clone().map_err(GuestError::Duplicate)?);
        let mut hello = HelloReader::new(FrameReader::new(input));
        let agreed =
            (hello.read_host_answer(GuestHello::CURRENT)).map_err(GuestError::Handshake)?;
        socket
            .set_nonblocking(true)
            .map_err(GuestError::NonBlocking)?;
        Ok(Self {
            socket,
            reader: SocketReader::new(hello.into_frames(), agreed),
            writer: SocketWriter::new(FrameWriter::new(output), agreed),
            sending,
            view,
            measurer,
            viewport: None,
            unframed_viewport: false,
            scene: SceneRevisions::new(),
            sent_cursor: Cursor::default(),
            sent_text_session: None,
            clock: Instant::now(),
            frames: IdCounter::default(),
            last_frame: None,
        })
    }

    pub(super) fn serve(mut self) -> Result<(), GuestError> {
        match self.serve_until_closed() {
            Err(error) if error.means_host_closed() => Ok(()),
            served => served,
        }
    }

    fn serve_until_closed(&mut self) -> Result<(), GuestError> {
        loop {
            let now = self.clock.elapsed();
            if let Some(viewport) = self.ready_for_frame()
                && self.needs_frame(now)
            {
                self.frame(viewport, now)?;
                self.send_changed_cursor()?;
                self.send_changed_text_session()?;
            }
            self.sending = (self.scene)
                .write_to(&mut self.writer)
                .map_err(GuestError::Write)?;
            let ready = self.wait(now)?;
            if ready.readable() && self.read()? == Flow::HostClosed {
                return Ok(());
            }
            if ready.writable() {
                self.sending = self.writer.send().map_err(GuestError::Write)?;
            }
        }
    }

    fn needs_frame(&self, now: Duration) -> bool {
        self.unframed_viewport
            || self.view.needs_visual_frame()
            || self
                .view
                .next_deadline()
                .is_some_and(|deadline| deadline <= now)
    }

    fn frame(&mut self, viewport: Viewport, now: Duration) -> Result<(), GuestError> {
        let sequence = self.frames.next_id().map_err(GuestError::FrameSequences)?;
        let timing = FrameTime {
            now,
            presentation: now,
            delta: self
                .last_frame
                .map_or(Duration::ZERO, |last| now.saturating_sub(last)),
            refresh: None,
            sequence,
        };
        let Self {
            view,
            measurer,
            scene,
            ..
        } = self;
        let failures = scene.frame(|collected| {
            frame_into_at(view, viewport, measurer, timing, collected).map_err(GuestError::Frame)
        })?;
        for failure in failures {
            log::warn!(
                "a component of the hosted view failed: {}",
                message_chain(failure)
            );
        }
        self.unframed_viewport = false;
        self.last_frame = Some(now);
        Ok(())
    }

    fn wait(&self, now: Duration) -> Result<SocketReadiness, GuestError> {
        let timeout = (self.view.next_deadline())
            .filter(|_| self.ready_for_frame().is_some())
            .map(|deadline| Timespec::try_from(deadline.saturating_sub(now)))
            .transpose()
            .map_err(GuestError::Deadline)?;
        let mut watched = [PollFd::new(&self.socket, socket_interest(self.sending))];
        poll_through_interrupts(&mut watched, timeout.as_ref()).map_err(GuestError::Wait)?;
        let [socket] = &watched;
        Ok(SocketReadiness::of(socket))
    }

    fn ready_for_frame(&self) -> Option<Viewport> {
        let flushed = self.sending == SendProgress::AllSent && self.scene.ready_for_frame();
        self.viewport.filter(|_| flushed)
    }

    fn read(&mut self) -> Result<Flow, GuestError> {
        loop {
            let attached = match self.reader.read() {
                Ok(Some(attached)) => attached,
                Ok(None) => return Ok(Flow::HostClosed),
                Err(error) if error.waits_for_input() => break,
                Err(error) => return Err(GuestError::Read(error)),
            };
            drop(attached.attachments);
            self.take(attached.read)?;
        }
        self.send_changed_cursor()?;
        self.send_changed_text_session()?;
        Ok(Flow::Serving)
    }

    fn take(&mut self, message: HostMessage) -> Result<(), GuestError> {
        match message {
            HostMessage::Viewport(viewport) => {
                self.viewport = Some(Viewport::new(viewport.size.get(), viewport.density));
                self.unframed_viewport = true;
            }
            HostMessage::Facts(facts) => provide_host_facts(&self.view, facts),
            HostMessage::Input(ForwardedInput { sequence, event }) => {
                let outcome = self.view.answer_input(event);
                self.write(GuestMessage::InputVerdict(InputVerdict {
                    sequence,
                    outcome,
                }))?;
            }
            HostMessage::Text(TextInput { session, command }) => {
                if (self.view.text_session()).is_some_and(|open| open.id == session) {
                    self.view.apply_text(command);
                }
            }
            HostMessage::Pull(ListPull {
                list: GuestList::Scene,
                count,
            }) => self.scene.pull(count),
            HostMessage::Pull(ListPull {
                list: GuestList::Accessibility,
                ..
            })
            | HostMessage::Surface(_)
            | HostMessage::Released(_)
            | HostMessage::FrameDue(_)
            | HostMessage::Presented(_) => {
                log::debug!("the hosted view ignores {message:?}");
            }
        }
        Ok(())
    }

    fn send_changed_cursor(&mut self) -> Result<(), GuestError> {
        let cursor = match self.view.cursor() {
            ShownCursor::Own(cursor) => cursor,
            ShownCursor::Grafted(_) => Cursor::default(),
        };
        if cursor == self.sent_cursor {
            return Ok(());
        }
        self.sent_cursor = cursor;
        self.write(GuestMessage::Cursor(cursor))
    }

    fn send_changed_text_session(&mut self) -> Result<(), GuestError> {
        let session = self.view.text_session();
        if session == self.sent_text_session {
            return Ok(());
        }
        self.sent_text_session.clone_from(&session);
        self.write(GuestMessage::TextSession(session))
    }

    fn write(&mut self, message: GuestMessage) -> Result<(), GuestError> {
        self.sending = (self.writer)
            .write_message(message, &[])
            .map_err(GuestError::Write)?;
        Ok(())
    }
}
