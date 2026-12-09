// SPDX-License-Identifier: GPL-3.0-only
use super::*;
use crate::frame_report::FrameReport;
use crate::renderer_actor::Rendered;
use crate::scheduler::{FrameKind, ViewState};
use crate::test_error::negative_cpu_time;
use lavashell_actor::SteppedClock;
use lavashell_core::animation::Tween;
use lavashell_core::frame::{FrameDemand, FrameTime, ThreadCpuClockError};
use lavashell_core::geometry::Viewport;
use lavashell_core::reactive::State;
use lavashell_core::view::View;
use lavashell_platform::{Drawn, FrameOutcome, SurfaceContents, SurfaceEvent};
use lavashell_renderer::{DrawFailure, DrawFailures};
use std::cell::RefCell;

pub(super) fn configured(size: Size) -> Result<PlatformEvent, IdsExhausted> {
    Ok(PlatformEvent::Surface(
        window_surface()?,
        SurfaceEvent::Configured {
            width: Some(size.width),
            height: Some(size.height),
            token: None,
            window: None,
        },
    ))
}

pub(super) fn start_frame(views: &mut Views, kind: FrameKind, time: FrameTime) -> TestResult {
    let frame = SchedulerOutput::Frame {
        surface: window_surface()?,
        kind,
        time,
    };
    views.actor.handle(ViewInput::Scheduler(frame))?;
    views.actor.turn()?;
    Ok(())
}

fn shown(
    views: &Views,
    time: FrameTime,
    cpu_time: Result<Duration, ThreadCpuClockError>,
) -> Result<ViewInput, TestError> {
    rendered(
        views,
        time,
        cpu_time,
        Drawn::unmeasured(FrameOutcome::Shown),
    )
}

fn rendered(
    views: &Views,
    time: FrameTime,
    cpu_time: Result<Duration, ThreadCpuClockError>,
    drawn: Drawn,
) -> Result<ViewInput, TestError> {
    let surface = window_surface()?;
    let scaled_viewport = (views.actor.surfaces.records().open_scaled_viewport(surface))
        .ok_or(TestError::Missing("the scaled viewport of the window"))?;
    let rendered = Rendered {
        surface,
        time,
        scaled_viewport,
        drawn,
        contents: SurfaceContents::Current,
        next_change: None,
        cpu_time,
    };
    Ok(ViewInput::Renderer(RendererOutput::Rendered(Box::new(
        rendered,
    ))))
}

#[test]
fn a_frame_resized_while_it_is_drawn_is_viewed_at_the_size_it_was_composed_at() -> TestResult {
    let mut setup = runtime_setup(vec![window("window")]);
    let viewed = Rc::new(RefCell::new(Vec::new()));
    let seen = Rc::clone(&viewed);
    setup.observers.view = Some(Box::new(move |_, _, viewport: Viewport, _: &View| {
        seen.borrow_mut().push(viewport.size);
    }));
    let mut views = Views::start(setup, Capability::ALL, host([]))?;
    let composed = Size::new(100.dp(), 100.dp());
    views.play([configured(composed)?])?;
    let time = FrameTime::default();
    start_frame(&mut views, FrameKind::Compose, time)?;
    start_frame(&mut views, FrameKind::Render, time)?;
    views.play([configured(Size::new(200.dp(), 100.dp()))?])?;
    let rendered = shown(&views, time, Ok(Duration::ZERO))?;
    views.actor.handle(rendered)?;
    assert_eq!(viewed.take(), [composed]);
    Ok(())
}

#[test]
fn a_frame_report_carries_the_failure_of_the_render_cpu_clock_beside_the_view_cpu_time()
-> TestResult {
    let mut setup = runtime_setup(vec![window("window")]);
    let reported = Rc::new(RefCell::new(Vec::new()));
    let reports = Rc::clone(&reported);
    setup.observers.frame_report = Some(Box::new(move |report: FrameReport| {
        reports
            .borrow_mut()
            .extend(report.submission.map(|submission| {
                (
                    submission.view_cpu_time.map(|_measured| ()),
                    submission.render_cpu_time,
                )
            }));
    }));
    let mut views = Views::start(setup, Capability::ALL, host([]))?;
    views.play([configured(Size::new(100.dp(), 100.dp()))?])?;
    let time = FrameTime::default();
    start_frame(&mut views, FrameKind::Compose, time)?;
    start_frame(&mut views, FrameKind::Render, time)?;
    let clock_failure = negative_cpu_time()?;
    let rendered = shown(&views, time, Err(clock_failure))?;
    views.actor.handle(rendered)?;
    assert_eq!(reported.take(), [(Ok(()), Err(clock_failure))]);
    Ok(())
}

#[test]
fn a_frame_report_counts_each_kind_of_draw_the_renderer_left_out_of_the_frame() -> TestResult {
    let mut setup = runtime_setup(vec![window("window")]);
    let reported = Rc::new(RefCell::new(Vec::new()));
    let reports = Rc::clone(&reported);
    setup.observers.frame_report = Some(Box::new(move |report: FrameReport| {
        (reports.borrow_mut()).extend(report.submission.map(|submission| submission.draw_failures));
    }));
    let mut views = Views::start(setup, Capability::ALL, host([]))?;
    views.play([configured(Size::new(100.dp(), 100.dp()))?])?;
    let time = FrameTime::default();
    start_frame(&mut views, FrameKind::Compose, time)?;
    start_frame(&mut views, FrameKind::Render, time)?;
    let refused: DrawFailures = [
        DrawFailure::NumberRange,
        DrawFailure::NumberRange,
        DrawFailure::TextShaping,
    ]
    .into_iter()
    .collect();
    let drawn = Drawn {
        draw_failures: refused.clone(),
        ..Drawn::unmeasured(FrameOutcome::Shown)
    };
    views
        .actor
        .handle(rendered(&views, time, Ok(Duration::ZERO), drawn)?)?;
    assert_eq!(reported.take(), [refused]);
    Ok(())
}

#[test]
fn the_first_tick_on_a_clock_that_counts_from_long_before_the_run_passes_no_time() -> TestResult {
    let uptime = Duration::from_secs(36_000);
    let step = Duration::from_millis(16);
    let clock = SteppedClock::starting_at(uptime);
    let mut setup = runtime_setup(vec![window("window")]);
    let ticks = Rc::new(RefCell::new(Vec::new()));
    let recorded = Rc::clone(&ticks);
    setup.observers.tick = Some(Box::new(move |since_last_tick| {
        recorded.borrow_mut().push(since_last_tick);
    }));
    let mut views = Views::start_on(setup, Capability::ALL, host([]), Arc::new(clock.clone()))?;
    views.play([configured(Size::new(100.dp(), 100.dp()))?])?;
    start_frame(&mut views, FrameKind::Compose, FrameTime::default())?;
    clock.advance_to(uptime + step);
    start_frame(&mut views, FrameKind::Compose, FrameTime::default())?;
    assert_eq!(ticks.take(), [Duration::ZERO, step]);
    Ok(())
}

#[test]
fn an_animation_started_while_a_window_is_measured_runs_from_the_time_of_the_clock() -> TestResult {
    let uptime = Duration::from_secs(36_000);
    let fade_in = Duration::from_secs(1);
    let started = Rc::new(RefCell::new(None));
    let starting = Rc::clone(&started);
    let view = View::new(lavashell_test_fixtures::facts(), move |ui| {
        match ui.animate_presence("fade", 1.0_f64, 0.0, Tween::new(fade_in)) {
            Ok(animation) => *starting.borrow_mut() = Some(animation),
            Err(error) => ui.fail(error),
        }
    });
    let window = Window::new("window", "test.app");
    let setup = runtime_setup(vec![SurfaceSetup::Window(window, Box::new(view))]);
    let clock = Arc::new(SteppedClock::starting_at(uptime));
    let mut views = Views::start_on(setup, Capability::ALL, host([]), clock)?;
    views.play([configured(Size::new(100.dp(), 100.dp()))?])?;
    let halfway = uptime + fade_in / 2;
    let frame = FrameTime {
        now: halfway,
        presentation: halfway,
        ..FrameTime::default()
    };
    start_frame(&mut views, FrameKind::Compose, frame)?;
    let animation = (started.borrow().clone()).ok_or(TestError::Missing("the fade animation"))?;
    assert!(animation.is_running());
    assert!(animation.get() > 0.0 && animation.get() < 1.0);
    Ok(())
}

fn window_showing(number: &State<u32>) -> SurfaceSetup {
    let shown = number.clone();
    let view = View::new(lavashell_test_fixtures::facts(), move |_| shown.track());
    SurfaceSetup::Window(
        Window::new("window", "test.app").size(100.dp(), 100.dp()),
        Box::new(view),
    )
}

pub(super) fn composed(setup: RuntimeSetup) -> Result<Views, TestError> {
    let mut views = Views::start(setup, Capability::ALL, host([]))?;
    views.play([configured(Size::new(100.dp(), 100.dp()))?])?;
    start_frame(&mut views, FrameKind::Compose, FrameTime::default())?;
    Ok(views)
}

pub(super) fn wanted_view_state(views: &Views) -> Result<ViewState, TestError> {
    let Some(SchedulerInput::Wants { view, .. }) =
        views
            .actor
            .surfaces
            .wanted_frame(window_surface()?, false, views.actor.clock.now())
    else {
        return Err(TestError::Missing("the frame the window wants"));
    };
    Ok(view)
}

fn view_state_after_a_render(outcome: FrameOutcome) -> Result<ViewState, TestError> {
    let mut views = composed(runtime_setup(vec![window("window")]))?;
    let time = FrameTime::default();
    start_frame(&mut views, FrameKind::Render, time)?;
    let report = rendered(&views, time, Ok(Duration::ZERO), Drawn::unmeasured(outcome))?;
    views.actor.handle(report)?;
    wanted_view_state(&views)
}

#[test]
fn a_pending_frame_leaves_the_view_unchanged_for_the_scheduler_to_draw_again() -> TestResult {
    assert_eq!(
        view_state_after_a_render(FrameOutcome::Pending)?,
        ViewState::Unchanged
    );
    Ok(())
}

#[test]
fn a_frame_of_an_empty_surface_leaves_the_view_unchanged() -> TestResult {
    assert_eq!(
        view_state_after_a_render(FrameOutcome::EmptySurface)?,
        ViewState::Unchanged
    );
    Ok(())
}

#[test]
fn a_stale_frame_marks_the_view_changed() -> TestResult {
    assert_eq!(
        view_state_after_a_render(FrameOutcome::Stale)?,
        ViewState::Changed
    );
    Ok(())
}

#[test]
fn a_message_whose_handler_sets_state_a_view_reads_marks_the_view_changed() -> TestResult {
    let number = State::new(0_u32);
    let mut setup = runtime_setup(vec![window_showing(&number)]);
    let sender = (setup.messages).add(move |message: u32| number.set(message));
    let mut views = composed(setup)?;
    assert_eq!(wanted_view_state(&views)?, ViewState::Unchanged);
    assert_eq!(sender.send(7), Ok(()));
    views.actor.handle(ViewInput::Messages)?;
    assert_eq!(wanted_view_state(&views)?, ViewState::Changed);
    Ok(())
}

#[test]
fn a_message_whose_handler_changes_nothing_a_view_reads_leaves_the_view_unchanged() -> TestResult {
    let number = State::new(0_u32);
    let mut setup = runtime_setup(vec![window_showing(&number)]);
    let sender = (setup.messages).add(|_: u32| {});
    let mut views = composed(setup)?;
    assert_eq!(sender.send(7), Ok(()));
    views.actor.handle(ViewInput::Messages)?;
    assert_eq!(wanted_view_state(&views)?, ViewState::Unchanged);
    Ok(())
}

#[test]
fn views_whose_app_only_takes_messages_are_redrawn_on_change() {
    let mut setup = runtime_setup(vec![window("window")]);
    let _sender_is_not_used_here = (setup.messages).add(|_: u32| {});
    let on_change = RedrawPolicy {
        display_timed: Redraw::OnChange,
        app_timed: Redraw::OnChange,
    };
    assert_eq!(choose_redraw(&setup, false), on_change);
}

#[test]
fn a_frame_observer_redraws_continuously_only_the_surfaces_whose_frames_the_display_times() {
    let mut setup = runtime_setup(vec![window("window")]);
    setup.observers.frame = Some(Box::new(|_| {}));
    let redraw = RedrawPolicy {
        display_timed: Redraw::Continuous,
        app_timed: Redraw::OnChange,
    };
    assert_eq!(choose_redraw(&setup, false), redraw);
}

#[test]
fn a_shown_scene_redraws_every_surface_continuously() {
    let setup = runtime_setup(vec![window("window")]);
    let redraw = RedrawPolicy {
        display_timed: Redraw::Continuous,
        app_timed: Redraw::Continuous,
    };
    assert_eq!(choose_redraw(&setup, true), redraw);
}

fn idle_demanded(views: &mut Views) -> Result<Vec<PlatformRequest>, TestError> {
    let demand = SchedulerOutput::FrameDemand {
        surface: window_surface()?,
        demand: FrameDemand::Idle,
    };
    views.actor.handle(ViewInput::Scheduler(demand))?;
    Ok(views.requests.take_arrived()?)
}

#[test]
fn the_runtime_requests_a_frame_demand_for_a_surface_from_the_platform() -> TestResult {
    let mut views = views_of(vec![window("window")], Capability::ALL)?;
    let _opening_requests = views.requests.take_arrived()?;
    let surface = window_surface()?;
    assert!(matches!(
        idle_demanded(&mut views)?.as_slice(),
        [PlatformRequest::FrameDemand(demanded, FrameDemand::Idle)] if *demanded == surface
    ));
    Ok(())
}

#[test]
fn the_runtime_does_not_request_a_frame_demand_for_a_surface_it_closes() -> TestResult {
    let mut views = views_of(vec![window("window")], Capability::ALL)?;
    let _opening_and_closing_requests = views.step([closed(window_surface()?)])?;
    assert!(idle_demanded(&mut views)?.is_empty());
    Ok(())
}
