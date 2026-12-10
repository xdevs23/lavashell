// SPDX-License-Identifier: GPL-3.0-only
use super::GuestError;
use super::accessibility_revisions::AccessibilityRevisions;
use super::scene_revisions::SceneRevisions;
use crate::RefreshConfig;
use crate::host_facts::provide_host_facts;
use crate::socket_poll::{SocketReadiness, poll_through_interrupts, socket_interest};
use lavashell_actor::{Clock, MonotonicClock};
use lavashell_core::accessibility::ActionOutcome;
use lavashell_core::frame::FrameTime;
use lavashell_core::geometry::Viewport;
use lavashell_core::input_method::TextSession;
use lavashell_core::reactive::State;
use lavashell_core::view::{Cursor, ShownCursor, TextMeasurer, View, frame_into_at};
use lavashell_error_chain::message_chain;
use lavashell_hosting_protocol as protocol;
use lavashell_hosting_protocol::{
    AccessibilityControl, AttachedInput, AttachedOutput, ForwardedInput, FrameDue, FrameReader,
    FrameWriter, GuestHello, GuestList, GuestMessage, GuestToHost, HelloReader, HostMessage,
    HostToGuest, InputVerdict, ListPull, NonZeroDuration, Presented, RefreshSetting, RefreshTarget,
    SendProgress, SocketReader, SocketWriter, TextInput,
};
use lavashell_ids::IdCounter;
use rustix::event::{PollFd, Timespec};
use std::os::unix::net::UnixStream;
use std::time::Duration;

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
    accessibility: AccessibilityRevisions,
    sent_cursor: Cursor,
    sent_text_session: Option<TextSession>,
    refresh: State<RefreshConfig>,
    sent_refresh: RefreshConfig,
    pending_due: Option<FrameDue>,
    presented_refresh: Option<Duration>,
    clock: MonotonicClock,
    frames: IdCounter,
    last_frame: Option<Duration>,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Flow {
    Serving,
    HostClosed,
}

impl<M: TextMeasurer> GuestSession<M> {
    pub(super) fn connect(
        socket: UnixStream,
        mut view: View,
        measurer: M,
        refresh: State<RefreshConfig>,
    ) -> Result<Self, GuestError> {
        view.set_accessibility_active(false);
        let clock = MonotonicClock::start().map_err(GuestError::MonotonicClock)?;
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
        let mut session = Self {
            socket,
            reader: SocketReader::new(hello.into_frames(), agreed),
            writer: SocketWriter::new(FrameWriter::new(output), agreed),
            sending,
            view,
            measurer,
            viewport: None,
            unframed_viewport: false,
            scene: SceneRevisions::new(),
            accessibility: AccessibilityRevisions::new(),
            sent_cursor: Cursor::default(),
            sent_text_session: None,
            refresh,
            sent_refresh: RefreshConfig::Variable,
            pending_due: None,
            presented_refresh: None,
            clock,
            frames: IdCounter::default(),
            last_frame: None,
        };
        session.send_changed_refresh()?;
        Ok(session)
    }

    pub(super) fn serve(mut self) -> Result<(), GuestError> {
        match self.serve_until_closed() {
            Err(error) if error.means_host_closed() => Ok(()),
            served => served,
        }
    }

    fn serve_until_closed(&mut self) -> Result<(), GuestError> {
        loop {
            self.send_changed_refresh()?;
            let now = self.clock.now();
            if let Some(viewport) = self.ready_for_frame() {
                match self.sent_refresh {
                    RefreshConfig::Variable => {
                        if self.variable_frame_due(now) {
                            let sequence =
                                self.frames.next_id().map_err(GuestError::FrameSequences)?;
                            let timing =
                                self.frame_time(now, now, self.presented_refresh, sequence);
                            self.frame(viewport, timing)?;
                            self.send_changed_cursor()?;
                            self.send_changed_text_session()?;
                            self.send_changed_refresh()?;
                        }
                    }
                    RefreshConfig::Fixed(_) => {
                        if let Some(due) = self.pending_due.take()
                            && self.needs_frame(due.presentation.0)
                        {
                            let sequence =
                                self.frames.next_id().map_err(GuestError::FrameSequences)?;
                            let refresh = due
                                .refresh
                                .map(NonZeroDuration::get)
                                .or(self.presented_refresh);
                            let sample_now = now.min(due.presentation.0);
                            let timing =
                                self.frame_time(sample_now, due.presentation.0, refresh, sequence);
                            self.frame(viewport, timing)?;
                            self.send_changed_cursor()?;
                            self.send_changed_text_session()?;
                            self.send_changed_refresh()?;
                        }
                    }
                }
            }
            let scene_sending = (self.scene)
                .write_to(&mut self.writer)
                .map_err(GuestError::Write)?;
            let accessibility_sending = self.flush_accessibility()?;
            self.sending = match (scene_sending, accessibility_sending) {
                (SendProgress::AllSent, SendProgress::AllSent) => SendProgress::AllSent,
                _ => SendProgress::WaitsForWritable,
            };
            let ready = self.wait()?;
            if ready.readable() && self.read()? == Flow::HostClosed {
                return Ok(());
            }
            if ready.writable() {
                self.sending = self.writer.send().map_err(GuestError::Write)?;
            }
        }
    }

    fn frame_time(
        &self,
        now: Duration,
        presentation: Duration,
        refresh: Option<Duration>,
        sequence: u64,
    ) -> FrameTime {
        FrameTime {
            now,
            presentation,
            delta: self
                .last_frame
                .map_or(Duration::ZERO, |last| presentation.saturating_sub(last)),
            refresh,
            sequence,
        }
    }

    fn needs_frame(&self, at: Duration) -> bool {
        self.unframed_viewport
            || self.view.needs_visual_frame()
            || self
                .view
                .next_deadline()
                .is_some_and(|deadline| deadline <= at)
    }

    fn variable_frame_due(&self, now: Duration) -> bool {
        if self.unframed_viewport {
            return true;
        }
        if !self.needs_frame(now) {
            return false;
        }
        self.next_variable_pace().is_none_or(|due| now >= due)
    }

    fn next_variable_pace(&self) -> Option<Duration> {
        let last = self.last_frame?;
        let refresh = self.presented_refresh?;
        Some(last.saturating_add(refresh))
    }

    fn frame(&mut self, viewport: Viewport, timing: FrameTime) -> Result<(), GuestError> {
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
        self.last_frame = Some(timing.presentation);
        Ok(())
    }

    fn wait(&self) -> Result<SocketReadiness, GuestError> {
        let timeout =
            if self.sent_refresh == RefreshConfig::Variable && self.ready_for_frame().is_some() {
                let now = self.clock.now();
                if self.variable_frame_due(now) {
                    Some(Timespec::default())
                } else {
                    let target = if self.needs_frame(now) {
                        self.next_variable_pace()
                    } else {
                        self.view.next_deadline()
                    };
                    target
                        .map(|deadline| Timespec::try_from(deadline.saturating_sub(now)))
                        .transpose()
                        .map_err(GuestError::Deadline)?
                }
            } else {
                None
            };
        let mut watched = [PollFd::new(&self.socket, socket_interest(self.sending))];
        poll_through_interrupts(&mut watched, timeout.as_ref()).map_err(GuestError::Wait)?;
        let [socket] = &watched;
        Ok(SocketReadiness::of(socket))
    }

    fn flush_accessibility(&mut self) -> Result<SendProgress, GuestError> {
        if self
            .accessibility
            .write_to(&mut self.writer)
            .map_err(GuestError::Write)?
            == SendProgress::WaitsForWritable
        {
            return Ok(SendProgress::WaitsForWritable);
        }
        if self.accessibility.is_active() {
            if self.view.needs_visual_frame() || self.view.accessibility().nodes.is_empty() {
                return Ok(SendProgress::AllSent);
            }
            if self.view.needs_accessibility_update() {
                self.view.update_accessibility();
            }
        }
        self.accessibility.sync(self.view.accessibility())?;
        (self.accessibility)
            .write_to(&mut self.writer)
            .map_err(GuestError::Write)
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
        self.send_changed_refresh()?;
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
            HostMessage::FrameDue(due) if due.target == RefreshTarget::Scene => {
                if matches!(self.sent_refresh, RefreshConfig::Fixed(_)) {
                    self.pending_due = Some(due);
                }
            }
            HostMessage::Presented(Presented {
                target: RefreshTarget::Scene,
                sequence: _reported_by_host,
                at,
                refresh,
            }) => {
                self.view.record_presentation(at.0);
                self.presented_refresh = refresh.map(NonZeroDuration::get);
            }
            HostMessage::Pull(ListPull {
                list: GuestList::Accessibility,
                count,
            }) => self.accessibility.pull(count),
            HostMessage::Accessibility(AccessibilityControl::Activate) => {
                self.view.set_accessibility_active(true);
                self.view.set_accessibility_text_geometry(true);
                self.accessibility.set_active(true);
            }
            HostMessage::Accessibility(AccessibilityControl::Deactivate) => {
                self.view.set_accessibility_active(false);
                self.view.set_accessibility_text_geometry(false);
                self.accessibility.set_active(false);
            }
            HostMessage::Accessibility(AccessibilityControl::Action(request)) => {
                match self.view.accessibility_action(request) {
                    Ok(ActionOutcome::Performed) => {
                        if self.accessibility.is_active()
                            && !self.view.needs_visual_frame()
                            && self.view.needs_accessibility_update()
                        {
                            self.view.update_accessibility();
                        }
                    }
                    Ok(ActionOutcome::Ignored(_)) => {}
                    Err(error) => {
                        log::warn!(
                            "the hosted view could not perform an accessibility action: {}",
                            message_chain(error)
                        );
                    }
                }
            }
            HostMessage::Surface(_)
            | HostMessage::Released(_)
            | HostMessage::SurfaceLost(_)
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

    fn send_changed_refresh(&mut self) -> Result<(), GuestError> {
        let current = self.refresh.get();
        if current == self.sent_refresh {
            return Ok(());
        }
        self.sent_refresh = current;
        self.pending_due = None;
        self.write(GuestMessage::SetRefresh(RefreshSetting {
            target: RefreshTarget::Scene,
            refresh: protocol::RefreshConfig::from(current),
        }))
    }

    fn write(&mut self, message: GuestMessage) -> Result<(), GuestError> {
        self.sending = (self.writer)
            .write_message(message, &[])
            .map_err(GuestError::Write)?;
        Ok(())
    }
}
