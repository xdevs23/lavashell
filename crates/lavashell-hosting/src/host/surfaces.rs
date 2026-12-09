// SPDX-License-Identifier: GPL-3.0-only
mod conversion;
mod live;
#[cfg(test)]
mod tests;

use super::GuestDetached;
use super::connection::OutgoingHostMessage;
use conversion::{
    build_handed_buffers, convert_access, convert_alpha, convert_primaries, convert_rgb_format,
    convert_transfer, map_refusal, refusal_message, resolve_surface_modifiers,
};
use lavashell_actor::{Closed, Merge, MergeEffect, Outlet, Receiver, Sender, mailbox};
use lavashell_core::frame::FrameTime;
use lavashell_core::image::{StreamId, StreamImage};
use lavashell_draw::ExternalColor;
use lavashell_hosting_protocol::{
    ColorEncoding, FormatModifier, FrameDue, GuestDevice, HostMessage, Present, RecolorSurface,
    RefreshConfig, SurfaceFormat, SurfaceId, SurfacePixels, SurfaceRefusal, SurfaceRequest,
};
use lavashell_ids::{IdCounter, IdsExhausted};
use lavashell_platform::{
    ExportedBacking, ExportedSurface, ExportedSurfaceCommand, ExportedSurfaceEvent,
    ExportedSurfaceRefusal, ExportedSurfaceSpec, ExportedSurfaces,
};
use live::{LiveSurface, PendingSurface};
use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::time::Duration;

pub(super) use live::PresentOutcome;

pub(super) struct CreatedSurface {
    outcome: Option<Result<ExportedSurface, ExportedSurfaceRefusal>>,
    exporter: ExportedSurfaces,
}

impl CreatedSurface {
    fn new(
        outcome: Result<ExportedSurface, ExportedSurfaceRefusal>,
        exporter: ExportedSurfaces,
    ) -> Self {
        Self {
            outcome: Some(outcome),
            exporter,
        }
    }

    fn take(mut self) -> Option<Result<ExportedSurface, ExportedSurfaceRefusal>> {
        self.outcome.take()
    }
}

impl Drop for CreatedSurface {
    fn drop(&mut self) {
        if let Some(Ok(exported)) = self.outcome.take()
            && self
                .exporter
                .send(ExportedSurfaceCommand::Destroy {
                    stream: exported.stream,
                })
                .is_err()
        {
            log::debug!("the renderer ended before destroying an unadopted exported surface");
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct CreateId(u64);

pub(super) enum SurfaceArrival {
    Created {
        surface: SurfaceId,
        create_id: CreateId,
        created: CreatedSurface,
    },
    Event(ExportedSurfaceEvent),
}

impl Merge for SurfaceArrival {
    type Key = ();

    fn effect(&self) -> MergeEffect<()> {
        MergeEffect::Appends
    }
}

pub(super) enum SurfaceEventOutcome {
    None,
    Send(OutgoingHostMessage),
    Lost {
        surface: SurfaceId,
        outgoing: OutgoingHostMessage,
    },
}

pub(super) struct HostedSurfaces {
    exporter: ExportedSurfaces,
    arriving: Sender<SurfaceArrival>,
    arrivals: Receiver<SurfaceArrival>,
    guest_device: Option<GuestDevice>,
    create_ids: IdCounter,
    pending_creates: BTreeMap<SurfaceId, PendingSurface>,
    live: BTreeMap<SurfaceId, LiveSurface>,
    by_stream: HashMap<StreamId, SurfaceId>,
    retired: BTreeSet<SurfaceId>,
}

impl HostedSurfaces {
    pub(super) fn new(exporter: ExportedSurfaces) -> Self {
        let (arriving, arrivals) = mailbox();
        Self {
            exporter,
            arriving,
            arrivals,
            guest_device: None,
            create_ids: IdCounter::default(),
            pending_creates: BTreeMap::new(),
            live: BTreeMap::new(),
            by_stream: HashMap::new(),
            retired: BTreeSet::new(),
        }
    }

    pub(super) fn wake_on_arrival(&self, wake: Outlet<()>) {
        self.arrivals.on_arrival(move || {
            if wake.push(()).is_err() {
                log::debug!("cannot wake the host for a surface update because the host ended");
            }
        });
    }

    pub(super) fn take_arrived(&self) -> Result<Vec<SurfaceArrival>, Closed> {
        self.arrivals.take_arrived()
    }

    pub(super) fn set_device(&mut self, device: GuestDevice) {
        self.guest_device = Some(device);
    }

    pub(super) fn contains(&self, surface: SurfaceId) -> bool {
        self.live.contains_key(&surface)
            || self.pending_creates.contains_key(&surface)
            || self.retired.contains(&surface)
    }

    pub(super) fn image(&self, surface: SurfaceId) -> Option<&StreamImage> {
        self.live.get(&surface).and_then(LiveSurface::image)
    }

    fn refuse(&mut self, surface: SurfaceId, refusal: SurfaceRefusal) -> OutgoingHostMessage {
        if !self.retired.insert(surface) {
            log::debug!("recorded repeated retirement for refused surface {surface:?}");
        }
        refusal_message(surface, refusal)
    }

    pub(super) fn request(
        &mut self,
        request: SurfaceRequest,
    ) -> Result<Option<OutgoingHostMessage>, GuestDetached> {
        if self.live.contains_key(&request.surface)
            || self.pending_creates.contains_key(&request.surface)
        {
            return Err(GuestDetached::DuplicateSurface(request.surface));
        }
        if self.retired.remove(&request.surface) {
            log::debug!(
                "re-creating previously retired surface {:?}",
                request.surface
            );
        }
        let SurfacePixels::Rgb { format, alpha } = request.pixels else {
            return Ok(Some(
                self.refuse(request.surface, SurfaceRefusal::UnsupportedFormat),
            ));
        };
        let policy = match resolve_surface_modifiers(
            request.access,
            SurfaceFormat::Rgb(format),
            self.guest_device.as_ref(),
        ) {
            Ok(policy) => policy,
            Err(refusal) => return Ok(Some(self.refuse(request.surface, refusal))),
        };
        let color = ExternalColor {
            primaries: convert_primaries(request.primaries),
            transfer: convert_transfer(request.transfer),
            alpha: convert_alpha(alpha),
        };
        let spec = ExportedSurfaceSpec {
            width: request.size.width,
            height: request.size.height,
            format: convert_rgb_format(format),
            access: convert_access(request.access),
            buffers: request.buffers,
            allowed_modifiers: policy.allowed_modifiers,
            guest_render_node: policy.guest_render_node,
        };
        let create_id = match self.create_ids.next_id() {
            Ok(id) => CreateId(id),
            Err(exhausted) => {
                log::error!("surface creation ids exhausted: {exhausted}");
                return Ok(Some(
                    self.refuse(request.surface, SurfaceRefusal::Unavailable),
                ));
            }
        };
        let surface_id = request.surface;
        let events = self.arriving.outlet(SurfaceArrival::Event);
        let cleanup_exporter = self.exporter.clone();
        let reply = self
            .arriving
            .outlet(move |outcome| SurfaceArrival::Created {
                surface: surface_id,
                create_id,
                created: CreatedSurface::new(outcome, cleanup_exporter.clone()),
            });
        let command = ExportedSurfaceCommand::Create {
            spec,
            events,
            reply,
        };
        if self.exporter.send(command).is_err() {
            return Ok(Some(
                self.refuse(request.surface, SurfaceRefusal::Unavailable),
            ));
        }
        if self
            .pending_creates
            .insert(
                request.surface,
                PendingSurface {
                    create_id,
                    size: request.size,
                    color,
                    buffers: request.buffers,
                    refresh: request.refresh,
                },
            )
            .is_some()
        {
            log::error!(
                "replaced an unexpected pending surface for {:?}",
                request.surface
            );
        }
        Ok(None)
    }

    pub(super) fn finish_create(
        &mut self,
        surface: SurfaceId,
        create_id: CreateId,
        created: CreatedSurface,
    ) -> Option<OutgoingHostMessage> {
        let matches_pending = self
            .pending_creates
            .get(&surface)
            .is_some_and(|pending| pending.create_id == create_id);
        if !matches_pending {
            drop(created);
            return None;
        }
        let pending = self.pending_creates.remove(&surface)?;
        let outcome = created.take()?;
        let exported = match outcome {
            Ok(exported) => exported,
            Err(refusal) => return Some(self.refuse(surface, map_refusal(refusal))),
        };
        let ExportedBacking::DmaBuf { modifier, buffers } = exported.backing;
        let Some(handed) = build_handed_buffers(buffers, pending.buffers) else {
            self.send_destroy(exported.stream);
            return Some(self.refuse(surface, SurfaceRefusal::Unavailable));
        };
        let stream = exported.stream;
        if self.by_stream.insert(stream.clone(), surface).is_some() {
            log::error!("replaced an existing stream mapping for {stream:?}");
        }
        if self
            .live
            .insert(surface, LiveSurface::new(stream, surface, pending))
            .is_some()
        {
            log::error!("replaced an existing live surface for {surface:?}");
        }
        Some(OutgoingHostMessage::HandedBuffers {
            surface,
            modifier: FormatModifier(modifier.0),
            buffers: handed,
        })
    }

    pub(super) fn present(
        &mut self,
        present: Present,
        now: Duration,
    ) -> Result<PresentOutcome, GuestDetached> {
        if self.retired.contains(&present.surface) {
            return Ok(PresentOutcome::empty());
        }
        let surface = self
            .live
            .get_mut(&present.surface)
            .ok_or(GuestDetached::UnknownSurface(present.surface))?;
        surface.present(&self.exporter, present, now)
    }

    pub(super) fn flush_due_presents(
        &mut self,
        presentation: Duration,
    ) -> Result<Vec<(SurfaceId, StreamImage)>, GuestDetached> {
        let mut updates = Vec::new();
        for (&surface_id, surface) in &mut self.live {
            if let Some(image) = surface.flush_due_present(&self.exporter, presentation)? {
                updates.push((surface_id, image));
            }
        }
        Ok(updates)
    }

    pub(super) fn recolor(
        &mut self,
        recolor: RecolorSurface,
    ) -> Result<Option<StreamImage>, GuestDetached> {
        if self.retired.contains(&recolor.surface) {
            return Ok(None);
        }
        let is_known = self.live.contains_key(&recolor.surface)
            || self.pending_creates.contains_key(&recolor.surface);
        if !is_known {
            return Err(GuestDetached::UnknownSurface(recolor.surface));
        }
        let ColorEncoding::Rgb(alpha) = recolor.color.encoding else {
            return Err(GuestDetached::IncompatibleColor(recolor.surface));
        };
        let color = ExternalColor {
            primaries: convert_primaries(recolor.color.primaries),
            transfer: convert_transfer(recolor.color.transfer),
            alpha: convert_alpha(alpha),
        };
        if let Some(pending) = self.pending_creates.get_mut(&recolor.surface) {
            pending.color = color;
            return Ok(None);
        }
        let surface = self
            .live
            .get_mut(&recolor.surface)
            .ok_or(GuestDetached::UnknownSurface(recolor.surface))?;
        surface.recolor(&self.exporter, color)
    }

    pub(super) fn handle_event(&mut self, event: ExportedSurfaceEvent) -> SurfaceEventOutcome {
        match event {
            ExportedSurfaceEvent::BufferReleased {
                stream,
                buffer,
                after,
            } => {
                let Some(&surface_id) = self.by_stream.get(&stream) else {
                    log::debug!(
                        "ignored buffer release for unknown or destroyed stream {stream:?}"
                    );
                    return SurfaceEventOutcome::None;
                };
                let Some(surface) = self.live.get_mut(&surface_id) else {
                    log::debug!("ignored buffer release for non-live surface {surface_id:?}");
                    return SurfaceEventOutcome::None;
                };
                surface.release_buffer(surface_id, buffer);
                SurfaceEventOutcome::Send(OutgoingHostMessage::Released {
                    surface: surface_id,
                    buffer,
                    after,
                })
            }
            ExportedSurfaceEvent::Lost { stream } => {
                let Some(surface_id) = self.by_stream.remove(&stream) else {
                    log::debug!("ignored loss notice for unknown or destroyed stream {stream:?}");
                    return SurfaceEventOutcome::None;
                };
                drop(self.live.remove(&surface_id));
                if !self.retired.insert(surface_id) {
                    log::error!("recorded duplicate surface loss for {surface_id:?}");
                }
                SurfaceEventOutcome::Lost {
                    surface: surface_id,
                    outgoing: OutgoingHostMessage::Plain(HostMessage::SurfaceLost(surface_id)),
                }
            }
        }
    }

    pub(super) fn destroy(&mut self, surface: SurfaceId) -> Result<(), GuestDetached> {
        if self.pending_creates.remove(&surface).is_some() || self.retired.remove(&surface) {
            return Ok(());
        }
        let removed = self
            .live
            .remove(&surface)
            .ok_or(GuestDetached::UnknownSurface(surface))?;
        if self.by_stream.remove(&removed.stream) != Some(surface) {
            log::error!(
                "missing stream mapping while destroying surface {surface:?} ({:?})",
                removed.stream
            );
        }
        self.send_destroy(removed.stream);
        Ok(())
    }

    pub(super) fn set_refresh(
        &mut self,
        surface: SurfaceId,
        refresh: RefreshConfig,
    ) -> Result<(), GuestDetached> {
        if self.retired.contains(&surface) {
            return Ok(());
        }
        if let Some(pending) = self.pending_creates.get_mut(&surface) {
            pending.refresh = refresh;
            return Ok(());
        }
        let live = self
            .live
            .get_mut(&surface)
            .ok_or(GuestDetached::UnknownSurface(surface))?;
        live.set_refresh(refresh);
        Ok(())
    }

    pub(super) fn needs_frame(&self, now: Duration) -> bool {
        self.live.values().any(|surface| surface.needs_frame(now))
    }

    pub(super) fn next_deadline(&self) -> Option<Duration> {
        self.live
            .values()
            .filter_map(LiveSurface::next_deadline)
            .min()
    }

    pub(super) fn due_for_frame(
        &mut self,
        timing: FrameTime,
    ) -> Result<Vec<FrameDue>, IdsExhausted> {
        let mut due = Vec::new();
        for surface in self.live.values_mut() {
            if let Some(frame_due) = surface.due_for_frame(timing)? {
                due.push(frame_due);
            }
        }
        Ok(due)
    }

    pub(super) fn mark_framed(&mut self, mut is_shown: impl FnMut(SurfaceId) -> bool) {
        for (&surface_id, surface) in &mut self.live {
            if is_shown(surface_id) {
                surface.mark_framed();
            }
        }
    }

    pub(super) fn presented_messages(
        &mut self,
        at: Duration,
        refresh: Option<Duration>,
    ) -> Vec<HostMessage> {
        let mut messages = Vec::new();
        for (&surface_id, surface) in &mut self.live {
            surface.take_presented_messages(surface_id, at, refresh, &mut messages);
        }
        messages
    }

    pub(super) fn clear(&mut self) {
        self.pending_creates.clear();
        self.by_stream.clear();
        self.retired.clear();
        for surface in std::mem::take(&mut self.live).into_values() {
            self.send_destroy(surface.stream);
        }
    }

    fn send_destroy(&self, stream: StreamId) {
        if self
            .exporter
            .send(ExportedSurfaceCommand::Destroy { stream })
            .is_err()
        {
            log::debug!("skipped destroying an exported surface because the renderer stopped");
        }
    }
}

impl Drop for HostedSurfaces {
    fn drop(&mut self) {
        self.clear();
    }
}
