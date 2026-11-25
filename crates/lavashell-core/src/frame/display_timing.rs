// SPDX-License-Identifier: GPL-3.0-only
use super::grid::FrameGrid;
use std::time::Duration;

#[derive(Debug, Default)]
pub(crate) struct DisplayCadence {
    refresh: Option<Duration>,
    last_presented: Option<Duration>,
    render_cost: Duration,
    presentation_delay: Duration,
}

impl DisplayCadence {
    pub(crate) fn set_output_refresh(&mut self, interval: Option<Duration>) {
        self.refresh = interval.filter(|interval| !interval.is_zero());
    }

    pub(crate) fn record_presentation(&mut self, time: Duration, refresh: Option<Duration>) {
        if self.last_presented.is_some_and(|last| time <= last) {
            return;
        }
        self.set_output_refresh(refresh);
        self.last_presented = Some(time);
    }

    pub(crate) fn set_render_cost(&mut self, cost: Duration) {
        self.render_cost = cost;
    }

    pub(crate) fn set_presentation_delay(&mut self, delay: Duration) {
        self.presentation_delay = delay;
    }

    pub(crate) fn refresh(&self) -> Option<Duration> {
        self.refresh
    }

    pub(crate) fn predict(&self, now: Duration) -> Duration {
        match self.refreshes() {
            Some(refreshes) => refreshes.after((now + self.render_cost).max(refreshes.first())),
            None => now + self.presentation_delay,
        }
    }

    pub(crate) fn start_for(&self, presentation: Duration) -> Duration {
        match self.refreshes() {
            Some(refreshes) => (refreshes.before(presentation))
                .filter(|refresh| *refresh > refreshes.first())
                .map_or(Duration::ZERO, |refresh| {
                    refresh.saturating_sub(self.render_cost)
                }),
            None => presentation.saturating_sub(self.presentation_delay),
        }
    }

    fn refreshes(&self) -> Option<FrameGrid> {
        FrameGrid::new(self.last_presented?, self.refresh?)
    }
}
