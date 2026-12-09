// SPDX-License-Identifier: GPL-3.0-only
use super::Flow;
use super::list_intake::{ListIntake, ListStep};
use crate::host::GuestDetached;
use crate::host::arrival::{Arrival, ArrivedAccessibility, ArrivedScene};
use lavashell_hosting_protocol::{
    AccessibilityHead, GuestMessage, GuestRead, GuestToHost, HostMessage, HostToGuest, Present,
    RecolorSurface, RefreshSetting, RefreshTarget, SceneHead, SendProgress, SocketReader,
    SocketWriter, SurfaceAnswer, SurfaceOutcome, SurfaceRefusal,
};

pub(super) struct Session {
    reader: SocketReader<GuestToHost>,
    writer: SocketWriter<HostToGuest>,
    sending: SendProgress,
    scene: ListIntake<SceneHead>,
    accessibility: ListIntake<AccessibilityHead>,
}

impl Session {
    pub(super) fn begin(
        reader: SocketReader<GuestToHost>,
        writer: SocketWriter<HostToGuest>,
        sending: SendProgress,
        queued: &[HostMessage],
    ) -> Result<Self, GuestDetached> {
        let mut session = Self {
            reader,
            writer,
            sending,
            scene: ListIntake::new(|| GuestDetached::UnexpectedSceneFrame),
            accessibility: ListIntake::new(|| GuestDetached::UnexpectedAccessibilityFrame),
        };
        session.write(&HostMessage::Pull(
            ListIntake::<SceneHead>::pull_whole_revisions(),
        ))?;
        queued
            .iter()
            .try_for_each(|message| session.write(message))?;
        Ok(session)
    }

    pub(super) fn sending(&self) -> SendProgress {
        self.sending
    }

    pub(super) fn write(&mut self, message: &HostMessage) -> Result<(), GuestDetached> {
        self.sending = (self.writer)
            .write_message(message, &[])
            .map_err(GuestDetached::Write)?;
        Ok(())
    }

    pub(super) fn send(&mut self) -> Result<(), GuestDetached> {
        self.sending = self.writer.send().map_err(GuestDetached::Write)?;
        Ok(())
    }

    pub(super) fn read(
        &mut self,
        mut arrive: impl FnMut(Arrival) -> Flow,
    ) -> Result<Flow, GuestDetached> {
        loop {
            let attached = match self.reader.read() {
                Ok(Some(attached)) => attached,
                Ok(None) => return Err(GuestDetached::Ended),
                Err(error) if error.waits_for_input() => return Ok(Flow::Serving),
                Err(error) => return Err(GuestDetached::Read(error)),
            };
            drop(attached.attachments);
            if let Some(arrival) = self.take(attached.read)?
                && arrive(arrival) == Flow::Stopped
            {
                return Ok(Flow::Stopped);
            }
        }
    }

    fn take(&mut self, read: GuestRead) -> Result<Option<Arrival>, GuestDetached> {
        match read {
            GuestRead::Message(message) => self.take_message(message),
            GuestRead::Scene(read) => Ok(match self.scene.take(read)? {
                ListStep::Staged => None,
                ListStep::Arrived(arrived) => Some(Arrival::Scene(ArrivedScene {
                    revision: arrived.head.revision,
                    base: arrived.head.base,
                    elements: arrived.elements,
                })),
            }),
            GuestRead::Accessibility(read) => Ok(match self.accessibility.take(read)? {
                ListStep::Staged => None,
                ListStep::Arrived(arrived) => Some(Arrival::Accessibility(ArrivedAccessibility {
                    revision: arrived.head.revision,
                    base: arrived.head.base,
                    root: arrived.head.root,
                    focus: arrived.head.focus,
                    changes: arrived.elements,
                })),
            }),
        }
    }

    fn take_message(&mut self, message: GuestMessage) -> Result<Option<Arrival>, GuestDetached> {
        match message {
            GuestMessage::InputVerdict(verdict) => Ok(Some(Arrival::Verdict(verdict))),
            GuestMessage::Cursor(cursor) => Ok(Some(Arrival::Cursor(cursor))),
            GuestMessage::TextSession(session) => Ok(Some(Arrival::TextSession(session))),
            GuestMessage::RequestSurface(request) => {
                self.write(&HostMessage::Surface(SurfaceAnswer {
                    surface: request.surface,
                    outcome: SurfaceOutcome::Refused(SurfaceRefusal::UnsupportedFormat),
                }))?;
                Ok(None)
            }
            GuestMessage::SetRefresh(RefreshSetting {
                target: RefreshTarget::Scene,
                refresh,
            }) => Ok(Some(Arrival::Refresh(refresh))),
            GuestMessage::SetRefresh(RefreshSetting {
                target: RefreshTarget::Surface(surface),
                ..
            })
            | GuestMessage::Present(Present { surface, .. })
            | GuestMessage::RecolorSurface(RecolorSurface { surface, .. })
            | GuestMessage::DestroySurface(surface) => Err(GuestDetached::UnknownSurface(surface)),
            GuestMessage::Device(_) | GuestMessage::Focus(_) | GuestMessage::PreferredSize(_) => {
                log::debug!("the host ignores {message:?} sent by the guest");
                Ok(None)
            }
        }
    }
}
