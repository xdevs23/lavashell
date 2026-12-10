// SPDX-License-Identifier: GPL-3.0-only
use super::{FrameKind, FrameSequence, Redraw, RedrawPolicy, ViewState};
use lavashell_core::frame::{
    FrameClock, FrameDemand, FrameMetrics, FrameTime, FrameTimer, PresentationTracker,
    PresentedFrame, ThreadCpuClockError,
};
use lavashell_platform::{DisplayFrameTiming, FrameOutcome};
use std::time::Duration;

const PENDING_RETRY_WITHOUT_REFRESH: Duration = Duration::from_millis(16);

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
        commits_state: bool,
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

#[derive(Clone, Copy)]
enum Trigger {
    Redraw(Redraw),
    ViewChange,
}

#[derive(Clone, Copy, Debug)]
enum DisplayAnchor {
    DisplayFrame { output_refresh: Option<Duration> },
    Presented { refresh: Option<Duration> },
}

impl Default for DisplayAnchor {
    fn default() -> Self {
        Self::DisplayFrame {
            output_refresh: None,
        }
    }
}

impl DisplayAnchor {
    fn refresh(self) -> Option<Duration> {
        match self {
            Self::DisplayFrame { output_refresh } => output_refresh,
            Self::Presented { refresh } => refresh,
        }
    }
}

#[derive(Debug, Default)]
pub(super) struct Pacing {
    clock: FrameClock,
    telemetry: PresentationTracker,
    anchor: DisplayAnchor,
    render_cpu_cost: Duration,
    display_lead: Duration,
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
        self.anchor = DisplayAnchor::DisplayFrame {
            output_refresh: self.anchor.refresh(),
        };
        self.display_lead = Duration::ZERO;
        self.clock.set_render_cost(self.render_cpu_cost);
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
        let normalized = refresh.filter(|interval| !interval.is_zero());
        match &mut self.anchor {
            DisplayAnchor::DisplayFrame { output_refresh } => *output_refresh = normalized,
            DisplayAnchor::Presented { refresh: known } if *known != normalized => {
                self.anchor = DisplayAnchor::DisplayFrame {
                    output_refresh: normalized,
                };
            }
            DisplayAnchor::Presented { .. } => {}
        }
        self.clock.set_output_refresh(refresh);
    }

    pub fn set_timer(&mut self, timer: FrameTimer) {
        self.clock.set_timer(timer);
    }

    pub fn announce_demand(&mut self, redraw: RedrawPolicy, now: Duration) -> Option<FrameDemand> {
        let FrameTimer::App(_due_times_read_by_next_frame) = self.clock.timer() else {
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
        let (display_ready, commits_state) = match self.stage {
            Stage::Drawing {
                sequence,
                display_ready,
                commits_state,
            } if sequence == frame.sequence => (display_ready, commits_state),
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
                    self.render_cpu_cost = cost;
                    self.clock.set_render_cost(cost.max(self.display_lead));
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
                self.leave_unrendered(Some(pending_retry(frame)), commits_state);
                self.undrawn = true;
                None
            }
            FrameOutcome::EmptySurface => {
                self.leave_unrendered(None, commits_state);
                None
            }
        }
    }

    pub fn unrendered(&mut self, frame: FrameTime) {
        if let Stage::Drawing { sequence, .. } = self.stage
            && sequence == frame.sequence
        {
            self.leave_unrendered(next_refresh_after(frame), true);
        }
    }

    pub fn display_ready(
        &mut self,
        redraw: RedrawPolicy,
        now: Duration,
        timing: Option<DisplayFrameTiming>,
    ) -> Option<(FrameKind, FrameTime)> {
        if let Some(timing) = timing {
            self.apply_display_frame_timing(timing, now);
        }
        match &mut self.stage {
            stage @ Stage::Shown => *stage = Stage::Ready,
            Stage::Drawing { display_ready, .. } => *display_ready = true,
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
        let normalized = refresh.filter(|interval| !interval.is_zero());
        let Some(time) = time else {
            self.anchor = DisplayAnchor::DisplayFrame {
                output_refresh: normalized,
            };
            self.clock.set_output_refresh(refresh);
            self.telemetry.reset();
            return None;
        };
        self.anchor = DisplayAnchor::Presented {
            refresh: normalized,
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

    fn apply_display_frame_timing(&mut self, timing: DisplayFrameTiming, now: Duration) {
        let refresh = self.anchor.refresh();
        self.display_lead = display_frame_lead(timing, refresh);
        self.clock
            .set_render_cost(self.render_cpu_cost.max(self.display_lead));
        if let DisplayAnchor::DisplayFrame { output_refresh } = self.anchor {
            if let Some(expected) = timing.expected_presentation {
                self.clock
                    .set_presentation_delay(expected.saturating_sub(now));
            }
            let anchor = display_frame_anchor(timing, output_refresh, now);
            self.clock.record_presentation(anchor, output_refresh);
        }
    }

    pub fn wake(&self, now: Duration) -> Option<Duration> {
        let change = self.next_change.map(|change| self.clock.start_for(change));
        let (change, refresh) = match self.stage {
            Stage::Unrendered { next_refresh: None } => (None, None),
            Stage::Unrendered { next_refresh } => (change, next_refresh),
            Stage::Ready
            | Stage::Composing { .. }
            | Stage::Drawing { .. }
            | Stage::Shown
            | Stage::Windowless => (change, None),
        };
        [self.deadline, change, refresh]
            .into_iter()
            .flatten()
            .filter(|wake| *wake > now)
            .min()
    }

    fn leave_unrendered(&mut self, next_refresh: Option<Duration>, uncommitted: bool) {
        self.stage = Stage::Unrendered { next_refresh };
        self.uncommitted |= uncommitted;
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
        let surface_redraw = Trigger::Redraw(redraw.redraw_for(self.clock.timer()));
        let (trigger, free) = match self.stage {
            Stage::Composing { .. } | Stage::Drawing { .. } => return NextFrame::Later,
            Stage::Shown => (surface_redraw, false),
            Stage::Ready | Stage::Windowless => (surface_redraw, true),
            Stage::Unrendered { next_refresh: None } => (Trigger::ViewChange, !self.uncommitted),
            Stage::Unrendered {
                next_refresh: Some(next_refresh),
            } => (surface_redraw, !self.uncommitted && next_refresh <= now),
        };
        let Some(view) = self.wanted else {
            return NextFrame::Nothing;
        };
        match self.kind_wanted(view, trigger, now) {
            Some(kind) if free && self.clock.is_due(now) => NextFrame::Start(kind),
            Some(_) => NextFrame::Later,
            None if self.wake(now).is_some() => NextFrame::Later,
            None => NextFrame::Nothing,
        }
    }

    fn kind_wanted(&self, view: ViewState, trigger: Trigger, now: Duration) -> Option<FrameKind> {
        match (view, trigger) {
            (ViewState::Unconfigured | ViewState::AwaitsCompositorLayout, _)
            | (ViewState::Unchanged, Trigger::ViewChange) => None,
            (ViewState::Changed, _)
            | (ViewState::Unchanged | ViewState::Slots, Trigger::Redraw(Redraw::Continuous)) => {
                Some(FrameKind::Compose)
            }
            (ViewState::Slots, _) => Some(FrameKind::Slots),
            (ViewState::Unchanged, Trigger::Redraw(Redraw::OnChange)) => {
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
            FrameKind::Compose | FrameKind::Slots => {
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
            commits_state: self.uncommitted,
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

fn display_frame_lead(timing: DisplayFrameTiming, refresh: Option<Duration>) -> Duration {
    let Some((expected, refresh)) = timing
        .expected_presentation
        .zip(refresh.filter(|interval| !interval.is_zero()))
    else {
        return Duration::ZERO;
    };
    expected
        .saturating_sub(timing.frame_time)
        .saturating_sub(refresh)
}

fn display_frame_anchor(
    timing: DisplayFrameTiming,
    refresh: Option<Duration>,
    now: Duration,
) -> Duration {
    let Some((expected, refresh)) = timing
        .expected_presentation
        .zip(refresh.filter(|interval| !interval.is_zero()))
    else {
        return timing.frame_time;
    };
    if expected <= now {
        return expected;
    }
    let cycles = expected
        .saturating_sub(now)
        .as_nanos()
        .div_ceil(refresh.as_nanos());
    u32::try_from(cycles)
        .ok()
        .and_then(|cycles| refresh.checked_mul(cycles))
        .and_then(|offset| expected.checked_sub(offset))
        .unwrap_or(timing.frame_time)
}

fn next_refresh_after(frame: FrameTime) -> Option<Duration> {
    frame.refresh.map(|refresh| frame.now + refresh)
}

fn pending_retry(frame: FrameTime) -> Duration {
    match next_refresh_after(frame) {
        Some(refresh) => refresh,
        None if frame.presentation > frame.now => frame.presentation,
        None => frame.now + PENDING_RETRY_WITHOUT_REFRESH,
    }
}
