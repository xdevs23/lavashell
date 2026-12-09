// SPDX-License-Identifier: GPL-3.0-only
use super::list_intake::{ListIntake, ListStep};
use super::{Flow, OutgoingHostMessage};
use crate::host::GuestDetached;
use crate::host::arrival::{Arrival, ArrivedAccessibility, ArrivedScene};
use crate::socket_poll::{FenceReadiness, poll_fence_readiness};
use lavashell_hosting_protocol::{
    AccessibilityHead, GuestMessage, GuestRead, GuestToHost, HandedBuffer, HandedSurface,
    HostMessage, HostToGuest, Present, RecolorSurface, Released, SceneHead, SendProgress,
    SocketReader, SocketWriter, SurfaceAnswer, SurfaceId, SurfaceOutcome,
};
use lavashell_platform::BufferIndex;
use std::collections::BTreeMap;
use std::os::fd::{AsFd, OwnedFd};

struct PendingFence {
    leading_recolors: Vec<RecolorSurface>,
    present: Present,
    fence: OwnedFd,
    trailing_recolors: Vec<RecolorSurface>,
}

pub(super) struct Session {
    reader: SocketReader<GuestToHost>,
    writer: SocketWriter<HostToGuest>,
    sending: SendProgress,
    scene: ListIntake<SceneHead>,
    accessibility: ListIntake<AccessibilityHead>,
    pending_fences: BTreeMap<SurfaceId, PendingFence>,
}

impl Session {
    pub(super) fn begin(
        reader: SocketReader<GuestToHost>,
        writer: SocketWriter<HostToGuest>,
        sending: SendProgress,
        queued: Vec<OutgoingHostMessage>,
    ) -> Result<Self, GuestDetached> {
        let mut session = Self {
            reader,
            writer,
            sending,
            scene: ListIntake::new(|| GuestDetached::UnexpectedSceneFrame),
            accessibility: ListIntake::new(|| GuestDetached::UnexpectedAccessibilityFrame),
            pending_fences: BTreeMap::new(),
        };
        session.write(OutgoingHostMessage::Plain(HostMessage::Pull(
            ListIntake::<SceneHead>::pull_whole_revisions(),
        )))?;
        queued
            .into_iter()
            .try_for_each(|message| session.write(message))?;
        Ok(session)
    }

    pub(super) fn sending(&self) -> SendProgress {
        self.sending
    }

    pub(super) fn pending_fences(&self) -> Vec<(SurfaceId, &OwnedFd)> {
        self.pending_fences
            .iter()
            .map(|(&surface, pending)| (surface, &pending.fence))
            .collect()
    }

    pub(super) fn finish_ready_fences(
        &mut self,
        ready: &[SurfaceId],
        mut arrive: impl FnMut(Arrival) -> Flow,
    ) -> Flow {
        for &surface in ready {
            let Some(pending) = self.pending_fences.remove(&surface) else {
                continue;
            };
            for recolor in pending.leading_recolors {
                if arrive(Arrival::RecolorSurface(recolor)) == Flow::Stopped {
                    return Flow::Stopped;
                }
            }
            if arrive(Arrival::Present(pending.present)) == Flow::Stopped {
                return Flow::Stopped;
            }
            for recolor in pending.trailing_recolors {
                if arrive(Arrival::RecolorSurface(recolor)) == Flow::Stopped {
                    return Flow::Stopped;
                }
            }
        }
        Flow::Serving
    }

    pub(super) fn write(&mut self, outgoing: OutgoingHostMessage) -> Result<(), GuestDetached> {
        self.sending = match outgoing {
            OutgoingHostMessage::Plain(message) => {
                if let HostMessage::SurfaceLost(surface) = message {
                    self.clear_pending_fences(surface);
                }
                self.writer
                    .write_message(&message, &[])
                    .map_err(GuestDetached::Write)?
            }
            OutgoingHostMessage::HandedBuffers {
                surface,
                modifier,
                buffers,
            } => {
                let mut fds = Vec::with_capacity(buffers.as_slice().len());
                let planes = buffers.map(|buffer| {
                    fds.push(buffer.fd);
                    buffer.planes
                });
                let borrowed: Vec<_> = fds.iter().map(AsFd::as_fd).collect();
                self.writer
                    .write_with_attachments(&borrowed, |attachments| {
                        let handed = planes.try_map(|planes| {
                            Ok(HandedBuffer {
                                memory: attachments.next_index()?,
                                planes,
                            })
                        })?;
                        Ok(HostMessage::Surface(SurfaceAnswer {
                            surface,
                            outcome: SurfaceOutcome::Handed(HandedSurface::Buffers {
                                modifier,
                                buffers: handed,
                            }),
                        }))
                    })
                    .map_err(GuestDetached::Write)?
            }
            OutgoingHostMessage::Released {
                surface,
                buffer,
                after,
            } => {
                let borrowed: Vec<_> = after.iter().map(AsFd::as_fd).collect();
                self.writer
                    .write_with_attachments(&borrowed, |attachments| {
                        let after = if after.is_some() {
                            Some(attachments.next_index()?)
                        } else {
                            None
                        };
                        Ok(HostMessage::Released(Released {
                            surface,
                            buffer: buffer.0,
                            after,
                        }))
                    })
                    .map_err(GuestDetached::Write)?
            }
        };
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
            for arrival in self.take(attached.read, attached.attachments)? {
                if arrive(arrival) == Flow::Stopped {
                    return Ok(Flow::Stopped);
                }
            }
        }
    }

    fn take(
        &mut self,
        read: GuestRead,
        attachments: Vec<OwnedFd>,
    ) -> Result<Vec<Arrival>, GuestDetached> {
        match read {
            GuestRead::Message(message) => self.take_message(message, attachments),
            GuestRead::Scene(read) => {
                drop(attachments);
                Ok(match self.scene.take(read)? {
                    ListStep::Staged => Vec::new(),
                    ListStep::Arrived(arrived) => vec![Arrival::Scene(ArrivedScene {
                        revision: arrived.head.revision,
                        base: arrived.head.base,
                        elements: arrived.elements,
                    })],
                })
            }
            GuestRead::Accessibility(read) => {
                drop(attachments);
                Ok(match self.accessibility.take(read)? {
                    ListStep::Staged => Vec::new(),
                    ListStep::Arrived(arrived) => {
                        vec![Arrival::Accessibility(ArrivedAccessibility {
                            revision: arrived.head.revision,
                            base: arrived.head.base,
                            root: arrived.head.root,
                            focus: arrived.head.focus,
                            changes: arrived.elements,
                        })]
                    }
                })
            }
        }
    }

    fn take_message(
        &mut self,
        message: GuestMessage,
        mut attachments: Vec<OwnedFd>,
    ) -> Result<Vec<Arrival>, GuestDetached> {
        match message {
            GuestMessage::InputVerdict(verdict) => Ok(vec![Arrival::Verdict(verdict)]),
            GuestMessage::Cursor(cursor) => Ok(vec![Arrival::Cursor(cursor)]),
            GuestMessage::TextSession(session) => Ok(vec![Arrival::TextSession(session)]),
            GuestMessage::Device(device) => Ok(vec![Arrival::Device(device)]),
            GuestMessage::RequestSurface(request) => Ok(vec![Arrival::RequestSurface(request)]),
            GuestMessage::Present(present) => self.take_present(present, attachments.pop()),
            GuestMessage::RecolorSurface(recolor) => {
                if let Some(pending) = self.pending_fences.get_mut(&recolor.surface) {
                    pending.trailing_recolors.push(recolor);
                    Ok(Vec::new())
                } else {
                    Ok(vec![Arrival::RecolorSurface(recolor)])
                }
            }
            GuestMessage::DestroySurface(surface) => {
                self.clear_pending_fences(surface);
                Ok(vec![Arrival::DestroySurface(surface)])
            }
            GuestMessage::SetRefresh(setting) => Ok(vec![Arrival::Refresh(setting)]),
            GuestMessage::Focus(_) | GuestMessage::PreferredSize(_) => {
                log::debug!("the host ignores {message:?} sent by the guest");
                Ok(Vec::new())
            }
        }
    }

    fn clear_pending_fences(&mut self, surface: SurfaceId) {
        drop(self.pending_fences.remove(&surface));
    }

    fn take_present(
        &mut self,
        present: Present,
        ready_fence: Option<OwnedFd>,
    ) -> Result<Vec<Arrival>, GuestDetached> {
        if self
            .pending_fences
            .get(&present.surface)
            .is_some_and(|pending| pending.present.buffer == present.buffer)
        {
            return Err(GuestDetached::BufferInUse {
                surface: present.surface,
                buffer: present.buffer,
            });
        }
        let carried_recolors = self.release_superseded(present.surface)?;
        let Some(fence) = ready_fence else {
            return Ok(Self::present_arrivals(carried_recolors, present));
        };
        if poll_fence_readiness(&fence).map_err(GuestDetached::Wait)? == FenceReadiness::Ready {
            return Ok(Self::present_arrivals(carried_recolors, present));
        }
        if self
            .pending_fences
            .insert(
                present.surface,
                PendingFence {
                    leading_recolors: carried_recolors,
                    present,
                    fence,
                    trailing_recolors: Vec::new(),
                },
            )
            .is_some()
        {
            log::error!(
                "replaced an unexpected pending fence for {:?}",
                present.surface
            );
        }
        Ok(Vec::new())
    }

    fn present_arrivals(recolors: Vec<RecolorSurface>, present: Present) -> Vec<Arrival> {
        let mut arrivals = Vec::with_capacity(recolors.len() + 1);
        arrivals.extend(recolors.into_iter().map(Arrival::RecolorSurface));
        arrivals.push(Arrival::Present(present));
        arrivals
    }

    fn release_superseded(
        &mut self,
        surface: SurfaceId,
    ) -> Result<Vec<RecolorSurface>, GuestDetached> {
        let Some(superseded) = self.pending_fences.remove(&surface) else {
            return Ok(Vec::new());
        };
        self.write(OutgoingHostMessage::Released {
            surface: superseded.present.surface,
            buffer: BufferIndex(superseded.present.buffer),
            after: Some(superseded.fence),
        })?;
        let mut carried = superseded.leading_recolors;
        carried.extend(superseded.trailing_recolors);
        Ok(carried)
    }
}

#[cfg(test)]
mod tests;
