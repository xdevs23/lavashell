// SPDX-License-Identifier: GPL-3.0-only
use super::accessibility_mirror::MirroredAccessibility;
use super::arrival::Arrival;
use super::connection::Connection;
use super::connection::list_intake::ListIntake;
use super::mirror::{MirrorFrameError, MirroredScene};
use super::refresh::ScenePacing;
use super::tickets::InputTickets;
use super::viewport::guest_viewport;
use super::{ConnectError, GuestDetached, HostedProcessReport};
use lavashell_actor::{Closed, Outlet, Receiver, mailbox};
use lavashell_core::accessibility::{
    AccessibilityTree, ActionOutcome, ActionRequest, IgnoredBecause,
};
use lavashell_core::frame::FrameTime;
use lavashell_core::geometry::Viewport;
use lavashell_core::input_method::{TextCommand, TextSession};
use lavashell_core::reactive::State;
use lavashell_core::scene::ChangeSink;
use lavashell_core::view::{BubbleTicket, Cursor, GraftDelivery};
use lavashell_error_chain::message_chain;
use lavashell_hosting_protocol::{
    AccessibilityControl, AccessibilityHead, AccessibilityRevision, ForwardedInput, GuestViewport,
    HostFacts, HostMessage, SceneRevision, TextInput,
};
use lavashell_runtime::ProcessGuest;
use std::cell::RefCell;
use std::mem;
use std::os::unix::net::UnixStream;
use std::rc::Rc;
use std::time::Duration;

pub(super) type ReportObserver = Box<dyn FnMut(HostedProcessReport<'_>)>;

#[derive(Clone)]
pub(super) struct GuestLink(Rc<Linked>);

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Attachment {
    Attached,
    Detached,
}

struct Linked {
    state: RefCell<LinkState>,
    attachment: State<Attachment>,
    observer: RefCell<ReportObserver>,
}

struct LinkState {
    connection: Option<Connection>,
    arrivals: Receiver<Arrival>,
    tickets: InputTickets,
    scene: MirroredScene,
    accessibility: MirroredAccessibility,
    sent_accessibility_active: bool,
    unhandled: Vec<BubbleTicket>,
    cursor: Cursor,
    cursor_shown: bool,
    text_session: Option<TextSession>,
    text_session_shown: bool,
    sent_viewport: Option<GuestViewport>,
    sent_facts: Option<HostFacts>,
    pacing: ScenePacing,
}

impl GuestLink {
    pub(super) fn connect(
        socket: UnixStream,
        observer: ReportObserver,
    ) -> Result<Self, ConnectError> {
        let (arriving, arrivals) = mailbox();
        let connection = Connection::start(socket, arriving)?;
        Ok(Self(Rc::new(Linked {
            state: RefCell::new(LinkState {
                connection: Some(connection),
                arrivals,
                tickets: InputTickets::default(),
                scene: MirroredScene::default(),
                accessibility: MirroredAccessibility::default(),
                sent_accessibility_active: false,
                unhandled: Vec::new(),
                cursor: Cursor::default(),
                cursor_shown: true,
                text_session: None,
                text_session_shown: true,
                sent_viewport: None,
                sent_facts: None,
                pacing: ScenePacing::default(),
            }),
            attachment: State::new(Attachment::Attached),
            observer: RefCell::new(observer),
        })))
    }

    pub(super) fn attachment(&self) -> Attachment {
        self.0.attachment.get()
    }

    pub(super) fn provide_facts(&self, facts: HostFacts) {
        self.0.state.borrow_mut().send_changed_facts(facts);
    }

    fn end_on_failure(&self, result: Result<(), GuestDetached>) {
        if let Err(cause) = result {
            self.detach(&cause);
        }
    }

    fn detach(&self, cause: &GuestDetached) {
        let connection = {
            let mut state = self.0.state.borrow_mut();
            let LinkState {
                tickets, unhandled, ..
            } = &mut *state;
            unhandled.extend(tickets.take_unsettled());
            state.scene = MirroredScene::default();
            state.accessibility.clear();
            state.sent_accessibility_active = false;
            state.cursor = Cursor::default();
            state.text_session = None;
            state.text_session_shown = false;
            state.pacing = ScenePacing::default();
            state.connection.take()
        };
        let Some(connection) = connection else {
            return;
        };
        log::warn!("detached the guest: {}", message_chain(cause));
        drop(connection);
        self.0.attachment.set(Attachment::Detached);
        (self.0.observer.borrow_mut())(HostedProcessReport::Detached(cause));
    }
}

impl LinkState {
    fn send(&self, message: HostMessage) {
        let Some(connection) = &self.connection else {
            return;
        };
        if connection.send(message).is_err() {
            log::debug!("dropped a message to the guest because the thread serving it ended");
        }
    }

    fn send_changed_facts(&mut self, facts: HostFacts) {
        if self.sent_facts.as_ref() != Some(&facts) {
            self.sent_facts = Some(facts.clone());
            self.send(HostMessage::Facts(facts));
        }
    }

    fn send_changed_viewport(&mut self, viewport: Viewport) {
        let viewport = match guest_viewport(viewport) {
            Ok(viewport) => viewport,
            Err(error) => {
                log::warn!(
                    "cannot send the viewport of the graft to the guest: {}",
                    message_chain(error)
                );
                return;
            }
        };
        if self.sent_viewport != Some(viewport) {
            self.sent_viewport = Some(viewport);
            self.send(HostMessage::Viewport(viewport));
        }
    }

    fn deliver(&mut self, delivery: GraftDelivery) -> Result<(), GuestDetached> {
        if self.connection.is_none() {
            if let GraftDelivery::Offered(_, ticket) = delivery {
                self.unhandled.push(ticket);
            }
            return Ok(());
        }
        let (event, sequence) = match delivery {
            GraftDelivery::Forwarded(event) => (event, self.tickets.forward()?),
            GraftDelivery::Offered(event, ticket) => (event, self.tickets.offer(ticket)?),
        };
        self.send(HostMessage::Input(ForwardedInput { sequence, event }));
        Ok(())
    }

    fn take(&mut self, arrival: Arrival) -> Result<Option<ArrivedReport>, GuestDetached> {
        match arrival {
            Arrival::Scene(scene) => self.scene.apply(scene).map(ArrivedReport::Scene).map(Some),
            Arrival::Accessibility(accessibility) => self
                .accessibility
                .apply(accessibility, self.sent_accessibility_active)
                .map(ArrivedReport::Accessibility)
                .map(Some),
            Arrival::Verdict(verdict) => {
                self.unhandled.extend(self.tickets.settle(verdict)?);
                Ok(None)
            }
            Arrival::Cursor(cursor) => {
                self.cursor = cursor;
                self.cursor_shown = false;
                Ok(None)
            }
            Arrival::TextSession(session) => {
                self.text_session = session;
                self.text_session_shown = false;
                Ok(None)
            }
            Arrival::Refresh(refresh) => {
                self.pacing.set_refresh(refresh);
                Ok(None)
            }
            Arrival::Detached(cause) => Err(cause),
        }
    }
}

enum ArrivedReport {
    Scene(SceneRevision),
    Accessibility(AccessibilityRevision),
}

impl ProcessGuest for GuestLink {
    fn wake_on_arrival(&self, wake: Outlet<()>) {
        self.0.state.borrow().arrivals.on_arrival(move || {
            if wake.push(()).is_err() {
                log::debug!(
                    "cannot wake the host for a message from the guest because the host ended"
                );
            }
        });
    }

    fn deliver(&self, delivery: GraftDelivery) {
        let delivered = self.0.state.borrow_mut().deliver(delivery);
        self.end_on_failure(delivered);
    }

    fn receive(&self) -> Vec<BubbleTicket> {
        let arrived = self.0.state.borrow().arrivals.take_arrived();
        let arrivals = match arrived {
            Ok(arrivals) => arrivals,
            Err(Closed) => vec![Arrival::Detached(GuestDetached::ServingEnded)],
        };
        for arrival in arrivals {
            if self.0.state.borrow().connection.is_none() {
                break;
            }
            let taken = self.0.state.borrow_mut().take(arrival);
            match taken {
                Ok(Some(ArrivedReport::Scene(revision))) => {
                    (self.0.observer.borrow_mut())(HostedProcessReport::SceneArrived(revision));
                }
                Ok(Some(ArrivedReport::Accessibility(revision))) => {
                    (self.0.observer.borrow_mut())(HostedProcessReport::AccessibilityArrived(
                        revision,
                    ));
                }
                Ok(None) => {}
                Err(cause) => self.detach(&cause),
            }
        }
        mem::take(&mut self.0.state.borrow_mut().unhandled)
    }

    fn needs_frame(&self, now: Duration) -> bool {
        let state = self.0.state.borrow();
        state.scene.needs_frame()
            || !state.cursor_shown
            || !state.text_session_shown
            || state.pacing.needs_frame(now)
    }

    fn next_deadline(&self) -> Option<Duration> {
        self.0.state.borrow().pacing.next_deadline()
    }

    fn frame_into(
        &self,
        viewport: Viewport,
        timing: FrameTime,
        sink: &mut dyn ChangeSink<Error = Closed>,
    ) -> Result<(), Closed> {
        let (framed, due_error) = {
            let mut state = self.0.state.borrow_mut();
            state.send_changed_viewport(viewport);
            let due_error = match state.pacing.due_for_frame(timing) {
                Ok(Some(due)) => {
                    state.send(HostMessage::FrameDue(due));
                    None
                }
                Ok(None) => None,
                Err(exhausted) => Some(GuestDetached::FrameSequencesExhausted(exhausted)),
            };
            state.cursor_shown = true;
            state.text_session_shown = true;
            (state.scene.frame_into(sink), due_error)
        };
        if let Some(error) = due_error {
            self.detach(&error);
        }
        match framed {
            Ok(()) => Ok(()),
            Err(MirrorFrameError::Sink(closed)) => Err(closed),
            Err(MirrorFrameError::Rebuild(error)) => {
                self.detach(&GuestDetached::Rebuild(error));
                Ok(())
            }
        }
    }

    fn presented(&self, at: Duration, refresh: Option<Duration>) {
        let state = self.0.state.borrow();
        let presented = ScenePacing::presented(at, refresh);
        state.send(HostMessage::Presented(presented));
    }

    fn cursor(&self) -> Cursor {
        self.0.state.borrow().cursor
    }

    fn text_session(&self) -> Option<TextSession> {
        self.0.state.borrow().text_session.clone()
    }

    fn apply_text(&self, command: TextCommand) {
        let state = self.0.state.borrow();
        if let Some(session) = &state.text_session {
            state.send(HostMessage::Text(TextInput {
                session: session.id,
                command,
            }));
        }
    }

    fn set_accessibility_active(&self, active: bool) {
        let mut state = self.0.state.borrow_mut();
        if state.sent_accessibility_active == active {
            return;
        }
        state.sent_accessibility_active = active;
        if !active {
            state.accessibility.hide();
        }
        let (pull, control) = if active {
            (
                ListIntake::<AccessibilityHead>::pull_whole_revisions(),
                AccessibilityControl::Activate,
            )
        } else {
            (
                ListIntake::<AccessibilityHead>::stop_pulling(),
                AccessibilityControl::Deactivate,
            )
        };
        state.send(HostMessage::Pull(pull));
        state.send(HostMessage::Accessibility(control));
    }

    fn accessibility_revision(&self) -> Option<u64> {
        let state = self.0.state.borrow();
        state
            .sent_accessibility_active
            .then(|| state.accessibility.revision())
            .flatten()
    }

    fn accessibility_tree(&self) -> Option<AccessibilityTree> {
        let state = self.0.state.borrow();
        state
            .sent_accessibility_active
            .then(|| state.accessibility.tree())
            .flatten()
    }

    fn accessibility_action(&self, request: ActionRequest) -> ActionOutcome {
        let state = self.0.state.borrow();
        if state.sent_accessibility_active && state.connection.is_some() {
            state.send(HostMessage::Accessibility(AccessibilityControl::Action(
                request,
            )));
            ActionOutcome::Performed
        } else {
            ActionOutcome::Ignored(IgnoredBecause::UnknownTarget)
        }
    }
}
