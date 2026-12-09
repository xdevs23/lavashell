// SPDX-License-Identifier: GPL-3.0-only
use lavashell_core::frame::{FrameGrid, FrameTime};
use lavashell_hosting_protocol::{
    FixedRate, FrameDue, FrameSequence, MonotonicInstant, NonZeroDuration, Presented,
    RefreshConfig, RefreshTarget, SurfaceId,
};
use lavashell_ids::{IdCounter, IdsExhausted};
use std::time::Duration;

pub(super) struct RefreshPacing {
    target: RefreshTarget,
    config: RefreshConfig,
    grid: Option<FrameGrid>,
    next_due: Option<Duration>,
    pending_nudge: bool,
    sequences: IdCounter,
}

impl RefreshPacing {
    pub(super) fn for_scene() -> Self {
        Self::new(RefreshTarget::Scene, RefreshConfig::Variable)
    }

    pub(super) fn for_surface(surface: SurfaceId, config: RefreshConfig) -> Self {
        Self::new(RefreshTarget::Surface(surface), config)
    }

    fn new(target: RefreshTarget, config: RefreshConfig) -> Self {
        Self {
            target,
            config,
            grid: None,
            next_due: None,
            pending_nudge: matches!(config, RefreshConfig::Fixed(FixedRate::Interval(_))),
            sequences: IdCounter::default(),
        }
    }

    pub(super) fn set_refresh(&mut self, config: RefreshConfig) {
        if self.config == config {
            return;
        }
        self.config = config;
        self.grid = None;
        self.next_due = None;
        self.pending_nudge = matches!(config, RefreshConfig::Fixed(FixedRate::Interval(_)));
    }

    pub(super) fn needs_frame(&self, now: Duration) -> bool {
        match self.config {
            RefreshConfig::Variable => false,
            RefreshConfig::Fixed(FixedRate::Display) => true,
            RefreshConfig::Fixed(FixedRate::Interval(_)) => {
                self.pending_nudge || self.next_due.is_some_and(|due| due <= now)
            }
        }
    }

    pub(super) fn next_deadline(&self) -> Option<Duration> {
        match self.config {
            RefreshConfig::Variable | RefreshConfig::Fixed(FixedRate::Display) => None,
            RefreshConfig::Fixed(FixedRate::Interval(_)) => self.next_due,
        }
    }

    pub(super) fn due_for_frame(
        &mut self,
        timing: FrameTime,
    ) -> Result<Option<FrameDue>, IdsExhausted> {
        let target_presentation = timing
            .presentation
            .saturating_add(timing.refresh.unwrap_or(Duration::ZERO));
        match self.config {
            RefreshConfig::Variable => {
                self.pending_nudge = false;
                self.grid = None;
                self.next_due = None;
                Ok(None)
            }
            RefreshConfig::Fixed(FixedRate::Display) => {
                let sequence = FrameSequence(self.sequences.next_id()?);
                self.grid = None;
                self.next_due = None;
                self.pending_nudge = false;
                Ok(Some(FrameDue {
                    target: self.target,
                    presentation: MonotonicInstant(target_presentation),
                    refresh: timing.refresh.and_then(NonZeroDuration::new),
                    sequence,
                }))
            }
            RefreshConfig::Fixed(FixedRate::Interval(interval)) => {
                self.pending_nudge = false;
                if let Some(due) = self.next_due
                    && timing.presentation < due
                {
                    return Ok(None);
                }
                let sequence = FrameSequence(self.sequences.next_id()?);
                let step = interval.get();
                let grid = if let Some(grid) = self.grid {
                    grid
                } else {
                    let Some(created) = FrameGrid::new(timing.presentation, step) else {
                        return Ok(None);
                    };
                    self.grid = Some(created);
                    created
                };
                self.next_due = Some(grid.after(timing.presentation));
                Ok(Some(FrameDue {
                    target: self.target,
                    presentation: MonotonicInstant(target_presentation),
                    refresh: Some(interval),
                    sequence,
                }))
            }
        }
    }

    pub(super) fn presented(
        target: RefreshTarget,
        sequence: Option<FrameSequence>,
        at: Duration,
        refresh: Option<Duration>,
    ) -> Presented {
        Presented {
            target,
            sequence,
            at: MonotonicInstant(at),
            refresh: refresh.and_then(NonZeroDuration::new),
        }
    }
}

#[cfg(test)]
mod tests;
