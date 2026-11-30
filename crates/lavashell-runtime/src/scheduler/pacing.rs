// SPDX-License-Identifier: GPL-3.0-only
use super::{FrameKind, FrameSequence, Redraw, RedrawPolicy, ViewState};
use lavashell_core::frame::{
    FrameClock, FrameDemand, FrameDueTimes, FrameMetrics, FrameTime, FrameTimer,
    PresentationTracker, PresentedFrame, ThreadCpuClockError,
};
use lavashell_platform::FrameOutcome;
use std::time::Duration;

#[derive(Clone, Copy, Debug, Default)]
enum Stage {
    #[default]
    Ready,
    Composing {
        frame: FrameTime,
    },
    Drawing {
        sequence: u64,
        display_ready: bool,
    },
    Shown,
    Unrendered {
        next_refresh: Option<Duration>,
    },
    Windowless,
}

enum NextFrame {
    Start(FrameKind),
    Later,
    Nothing,
}

#[derive(Debug, Default)]
pub(super) struct Pacing {
    clock: FrameClock,
    telemetry: PresentationTracker,
    stage: Stage,
    deadline: Option<Duration>,
    wanted: Option<ViewState>,
    next_change: Option<Duration>,
    undrawn: bool,
    uncommitted: bool,
    committing: bool,
    announced_demand: Option<FrameDemand>,
}

impl Pacing {
    pub fn want(
        &mut self,
        view: ViewState,
        deadline: Option<Duration>,
        redraw: RedrawPolicy,
        now: Duration,
    ) -> Option<(FrameKind, FrameTime)> {
        self.deadline = deadline;
        self.wanted = Some(view);
        self.start_wanted(redraw, now)
    }

    pub fn publish(&mut self, next_change: Option<Duration>) {
        self.next_change = next_change;
    }

    pub fn built(&mut self, sequence: Option<FrameSequence>) -> Option<(FrameKind, FrameTime)> {
        match self.stage {
            Stage::Composing { frame } if sequence >= Some(FrameSequence(frame.sequence)) => {
                Some(self.render(frame))
            }
            Stage::Ready
            | Stage::Composing { .. }
            | Stage::Drawing { .. }
            | Stage::Shown
            | Stage::Unrendered { .. }
            | Stage::Windowless => {
                self.undrawn = true;
                None
            }
        }
    }

    pub fn state_changed(&mut self) {
        self.uncommitted = true;
    }

    pub fn lose_window(&mut self) {
        self.stage = Stage::Windowless;
        self.wanted = None;
        self.undrawn = true;
        self.uncommitted = true;
        self.committing = false;
    }

    pub fn committed(&mut self) {
        self.committing = false;
    }

    pub fn start_commit(&mut self) -> bool {
        let free = matches!(
            self.stage,
            Stage::Ready | Stage::Shown | Stage::Unrendered { .. }
        );
        let starts = self.uncommitted && free && !self.committing;
        if starts {
            self.uncommitted = false;
            self.committing = true;
        }
        starts
    }

    pub fn output_refresh(&mut self, refresh: Option<Duration>) {
        self.clock.set_output_refresh(refresh);
    }

    pub fn set_frame_due_times(&mut self, due_times: FrameDueTimes) {
        self.clock.set_frame_due_times(due_times);
    }

    pub fn announce_demand(&mut self, redraw: RedrawPolicy, now: Duration) -> Option<FrameDemand> {
        let FrameTimer::App = self.clock.timer() else {
            return None;
        };
        let demand = match self.next_frame(redraw, now) {
            NextFrame::Start(_) | NextFrame::Later => FrameDemand::Wanted,
            NextFrame::Nothing => {
                self.wait_for_app_frame();
                FrameDemand::Idle
            }
        };
        (self.announced_demand.replace(demand) != Some(demand)).then_some(demand)
    }

    pub fn rendered(
        &mut self,
        frame: FrameTime,
        outcome: FrameOutcome,
        cost: Result<Duration, ThreadCpuClockError>,
        redraw: RedrawPolicy,
        now: Duration,
    ) -> Option<(FrameKind, FrameTime)> {
        let display_ready = match self.stage {
            Stage::Drawing {
                sequence,
                display_ready,
            } if sequence == frame.sequence => display_ready,
            Stage::Ready
            | Stage::Composing { .. }
            | Stage::Drawing { .. }
            | Stage::Shown
            | Stage::Unrendered { .. }
            | Stage::Windowless => {
                return None;
            }
        };
        match outcome {
            FrameOutcome::Shown => {
                if let Ok(cost) = cost {
                    self.clock.set_render_cost(cost);
                }
                self.stage = if display_ready {
                    Stage::Ready
                } else {
                    Stage::Shown
                };
                self.start_wanted(redraw, now)
            }
            FrameOutcome::Stale => Some(self.start(FrameKind::Compose, now)),
            FrameOutcome::Pending => {
                self.stage = Stage::Ready;
                None
            }
        }
    }

    pub fn unrendered(&mut self, frame: FrameTime) {
        if let Stage::Drawing { sequence, .. } = self.stage
            && sequence == frame.sequence
        {
            let next_refresh = frame.refresh.map(|refresh| frame.now + refresh);
            self.stage = Stage::Unrendered { next_refresh };
            self.uncommitted = true;
        }
    }

    pub fn display_ready(
        &mut self,
        redraw: RedrawPolicy,
        now: Duration,
    ) -> Option<(FrameKind, FrameTime)> {
        match self.stage {
            Stage::Shown => self.stage = Stage::Ready,
            Stage::Drawing { sequence, .. } => {
                self.stage = Stage::Drawing {
                    sequence,
                    display_ready: true,
                };
            }
            Stage::Ready
            | Stage::Composing { .. }
            | Stage::Unrendered { .. }
            | Stage::Windowless => {}
        }
        self.start_wanted(redraw, now)
    }

    pub fn presented(
        &mut self,
        frame: FrameTime,
        time: Option<Duration>,
        refresh: Option<Duration>,
    ) -> Option<FrameMetrics> {
        let Some(time) = time else {
            self.clock.set_output_refresh(refresh);
            self.telemetry.reset();
            return None;
        };
        self.clock
            .set_presentation_delay(time.saturating_sub(frame.now));
        self.clock.record_presentation(time, refresh);
        self.telemetry.presented(PresentedFrame {
            sequence: frame.sequence,
            animation_time: frame.presentation,
            presentation_time: time,
        })
    }

    pub fn wake(&self, now: Duration) -> Option<Duration> {
        let change = self.next_change.map(|change| self.clock.start_for(change));
        let refresh = match self.stage {
            Stage::Unrendered { next_refresh } => next_refresh,
            Stage::Ready
            | Stage::Composing { .. }
            | Stage::Drawing { .. }
            | Stage::Shown
            | Stage::Windowless => None,
        };
        [self.deadline, change, refresh]
            .into_iter()
            .flatten()
            .filter(|wake| *wake > now)
            .min()
    }

    fn start_wanted(
        &mut self,
        redraw: RedrawPolicy,
        now: Duration,
    ) -> Option<(FrameKind, FrameTime)> {
        match self.next_frame(redraw, now) {
            NextFrame::Start(kind) => Some(self.start(kind, now)),
            NextFrame::Later | NextFrame::Nothing => None,
        }
    }

    fn next_frame(&self, redraw: RedrawPolicy, now: Duration) -> NextFrame {
        let surface_redraw = redraw.redraw_for(self.clock.timer());
        let (redraw, free) = match self.stage {
            Stage::Composing { .. } | Stage::Drawing { .. } => return NextFrame::Later,
            Stage::Shown => (surface_redraw, false),
            Stage::Ready | Stage::Windowless => (surface_redraw, true),
            Stage::Unrendered { next_refresh: None } => (Redraw::OnChange, !self.uncommitted),
            Stage::Unrendered {
                next_refresh: Some(next_refresh),
            } => (surface_redraw, !self.uncommitted && next_refresh <= now),
        };
        let Some(view) = self.wanted else {
            return NextFrame::Nothing;
        };
        match self.kind_wanted(view, redraw, now) {
            Some(kind) if free && self.clock.is_due(now) => NextFrame::Start(kind),
            Some(_) => NextFrame::Later,
            None if self.wake(now).is_some() => NextFrame::Later,
            None => NextFrame::Nothing,
        }
    }

    fn kind_wanted(&self, view: ViewState, redraw: Redraw, now: Duration) -> Option<FrameKind> {
        match (view, redraw) {
            (ViewState::Unconfigured, _) => None,
            (ViewState::Changed, _) | (ViewState::Unchanged, Redraw::Continuous) => {
                Some(FrameKind::Compose)
            }
            (ViewState::Unchanged, Redraw::OnChange) => {
                (self.undrawn || self.moving(now)).then_some(FrameKind::Render)
            }
        }
    }

    fn wait_for_app_frame(&mut self) {
        if let Stage::Ready = self.stage {
            self.stage = Stage::Shown;
        }
    }

    fn start(&mut self, kind: FrameKind, now: Duration) -> (FrameKind, FrameTime) {
        self.wanted = None;
        let frame = self.clock.sample(now);
        match kind {
            FrameKind::Compose => {
                self.stage = Stage::Composing { frame };
                (kind, frame)
            }
            FrameKind::Render => self.render(frame),
        }
    }

    fn render(&mut self, frame: FrameTime) -> (FrameKind, FrameTime) {
        self.stage = Stage::Drawing {
            sequence: frame.sequence,
            display_ready: false,
        };
        self.undrawn = false;
        self.uncommitted = false;
        (FrameKind::Render, frame)
    }

    fn moving(&self, now: Duration) -> bool {
        let shown = self.clock.predict(now);
        self.next_change.is_some_and(|change| change <= shown)
    }
}
