// SPDX-License-Identifier: GPL-3.0-only
use super::CreateId;
use crate::host::GuestDetached;
use crate::host::connection::OutgoingHostMessage;
use crate::host::refresh::RefreshPacing;
use lavashell_core::frame::FrameTime;
use lavashell_core::image::{StreamId, StreamImage};
use lavashell_draw::ExternalColor;
use lavashell_hosting_protocol::{
    FrameDue, FrameSequence, HostMessage, Present, PresentTiming, RefreshConfig, RefreshTarget,
    SurfaceId, SurfaceSize,
};
use lavashell_ids::{IdCounter, IdsExhausted};
use lavashell_platform::{
    BufferIndex, ExportedSurfaceCommand, ExportedSurfaces, SurfaceGeneration,
};
use std::collections::BTreeSet;
use std::num::NonZeroU8;
use std::time::Duration;

#[derive(Clone, Copy)]
pub(super) struct PendingSurface {
    pub(super) create_id: CreateId,
    pub(super) size: SurfaceSize,
    pub(super) color: ExternalColor,
    pub(super) buffers: NonZeroU8,
    pub(super) refresh: RefreshConfig,
}

#[derive(Clone, Copy)]
pub(super) struct ScheduledPresent {
    pub(super) buffer: BufferIndex,
    pub(super) at: Duration,
}

#[derive(Default)]
pub(super) struct SurfacePresentationState {
    pending: Vec<Option<FrameSequence>>,
    framed: Vec<Option<FrameSequence>>,
}

impl SurfacePresentationState {
    pub(super) fn record_pending(&mut self, sequence: Option<FrameSequence>) {
        self.pending.push(sequence);
    }

    pub(super) fn mark_framed(&mut self) {
        self.framed.append(&mut self.pending);
    }

    pub(super) fn drain_framed(&mut self) -> std::vec::Drain<'_, Option<FrameSequence>> {
        self.framed.drain(..)
    }
}

pub(in crate::host) struct PresentOutcome {
    pub(in crate::host) shown: Option<StreamImage>,
    pub(in crate::host) released: Option<OutgoingHostMessage>,
}

impl PresentOutcome {
    pub(super) const fn empty() -> Self {
        Self {
            shown: None,
            released: None,
        }
    }
}

pub(super) struct LiveSurface {
    pub(super) stream: StreamId,
    size: SurfaceSize,
    color: ExternalColor,
    buffers: NonZeroU8,
    generations: IdCounter,
    latest_image: Option<StreamImage>,
    pacing: RefreshPacing,
    held_buffers: BTreeSet<BufferIndex>,
    scheduled: Option<ScheduledPresent>,
    presentation: SurfacePresentationState,
}

impl LiveSurface {
    pub(super) fn new(stream: StreamId, surface: SurfaceId, pending: PendingSurface) -> Self {
        Self {
            stream,
            size: pending.size,
            color: pending.color,
            buffers: pending.buffers,
            generations: IdCounter::after(0),
            latest_image: None,
            pacing: RefreshPacing::for_surface(surface, pending.refresh),
            held_buffers: BTreeSet::new(),
            scheduled: None,
            presentation: SurfacePresentationState::default(),
        }
    }

    pub(super) fn image(&self) -> Option<&StreamImage> {
        self.latest_image.as_ref()
    }

    pub(super) fn set_refresh(&mut self, refresh: RefreshConfig) {
        self.pacing.set_refresh(refresh);
    }

    pub(super) fn present(
        &mut self,
        exporter: &ExportedSurfaces,
        present: Present,
        now: Duration,
    ) -> Result<PresentOutcome, GuestDetached> {
        let buffer = BufferIndex(present.buffer);
        if buffer.0 >= self.buffers.get() {
            return Err(GuestDetached::InvalidBuffer {
                surface: present.surface,
                buffer: buffer.0,
            });
        }
        if !self.held_buffers.insert(buffer) {
            return Err(GuestDetached::BufferInUse {
                surface: present.surface,
                buffer: buffer.0,
            });
        }
        let superseded = self.scheduled.take().map(|older| {
            let removed = self.held_buffers.remove(&older.buffer);
            debug_assert!(removed);
            OutgoingHostMessage::Released {
                surface: present.surface,
                buffer: older.buffer,
                after: None,
            }
        });
        if let PresentTiming::At(instant) = present.timing {
            let target = instant.0;
            if target > now {
                self.scheduled = Some(ScheduledPresent { buffer, at: target });
                return Ok(PresentOutcome {
                    shown: None,
                    released: superseded,
                });
            }
        }
        let sequence = match present.timing {
            PresentTiming::Due(sequence) => Some(sequence),
            PresentTiming::At(_) | PresentTiming::Now => None,
        };
        let image = self.commit_present(exporter, buffer, sequence)?;
        Ok(PresentOutcome {
            shown: Some(image),
            released: superseded,
        })
    }

    pub(super) fn flush_due_present(
        &mut self,
        exporter: &ExportedSurfaces,
        presentation: Duration,
    ) -> Result<Option<StreamImage>, GuestDetached> {
        let Some(scheduled) = self.scheduled else {
            return Ok(None);
        };
        if scheduled.at > presentation {
            return Ok(None);
        }
        self.scheduled = None;
        self.commit_present(exporter, scheduled.buffer, None)
            .map(Some)
    }

    fn commit_present(
        &mut self,
        exporter: &ExportedSurfaces,
        buffer: BufferIndex,
        sequence: Option<FrameSequence>,
    ) -> Result<StreamImage, GuestDetached> {
        let generation = SurfaceGeneration(
            self.generations
                .next_id()
                .map_err(GuestDetached::SurfaceGenerationsExhausted)?,
        );
        let image = StreamImage {
            stream: self.stream.clone(),
            generation: generation.0,
            size: self.size.pixel_size(),
        };
        self.latest_image = Some(image.clone());
        self.presentation.record_pending(sequence);
        let command = ExportedSurfaceCommand::Present {
            stream: self.stream.clone(),
            generation,
            buffer,
            color: self.color,
        };
        if exporter.send(command).is_err() {
            log::debug!("dropped a surface present because the renderer stopped");
        }
        Ok(image)
    }

    pub(super) fn recolor(
        &mut self,
        exporter: &ExportedSurfaces,
        color: ExternalColor,
    ) -> Result<Option<StreamImage>, GuestDetached> {
        self.color = color;
        if self.latest_image.is_none() {
            return Ok(None);
        }
        let generation = SurfaceGeneration(
            self.generations
                .next_id()
                .map_err(GuestDetached::SurfaceGenerationsExhausted)?,
        );
        let image = StreamImage {
            stream: self.stream.clone(),
            generation: generation.0,
            size: self.size.pixel_size(),
        };
        self.latest_image = Some(image.clone());
        let command = ExportedSurfaceCommand::Recolor {
            stream: self.stream.clone(),
            generation,
            color,
        };
        if exporter.send(command).is_err() {
            log::debug!("dropped a surface recolor because the renderer stopped");
        }
        Ok(Some(image))
    }

    pub(super) fn release_buffer(&mut self, surface_id: SurfaceId, buffer: BufferIndex) {
        if !self.held_buffers.remove(&buffer) {
            log::warn!(
                "released buffer {buffer:?} of surface {surface_id:?} that was not marked held"
            );
        }
    }

    pub(super) fn needs_frame(&self, now: Duration) -> bool {
        self.pacing.needs_frame(now) || self.scheduled.is_some_and(|scheduled| scheduled.at <= now)
    }

    pub(super) fn next_deadline(&self) -> Option<Duration> {
        match (self.pacing.next_deadline(), self.scheduled) {
            (Some(pacing), Some(scheduled)) => Some(pacing.min(scheduled.at)),
            (Some(pacing), None) => Some(pacing),
            (None, Some(scheduled)) => Some(scheduled.at),
            (None, None) => None,
        }
    }

    pub(super) fn due_for_frame(
        &mut self,
        timing: FrameTime,
    ) -> Result<Option<FrameDue>, IdsExhausted> {
        self.pacing.due_for_frame(timing)
    }

    pub(super) fn mark_framed(&mut self) {
        self.presentation.mark_framed();
    }

    pub(super) fn take_presented_messages(
        &mut self,
        surface_id: SurfaceId,
        at: Duration,
        refresh: Option<Duration>,
        messages: &mut Vec<HostMessage>,
    ) {
        for sequence in self.presentation.drain_framed() {
            messages.push(HostMessage::Presented(RefreshPacing::presented(
                RefreshTarget::Surface(surface_id),
                sequence,
                at,
                refresh,
            )));
        }
    }
}
