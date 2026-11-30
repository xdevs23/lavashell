// SPDX-License-Identifier: GPL-3.0-only
use super::*;
use crate::controls_actor::ControlsError;
use crate::test_error::{TestError, TestResult};
use crate::test_host::{MeasuringRenderCpu, PresentingAtFrameTime, attachment, renderer_setup};
use crate::test_renderer::{DeviceLoss, TestBackend, TestRendererError};
use lavashell_actor::{SystemClock, mailbox};
use lavashell_core::geometry::{PixelScale, PixelSize, Size, Viewport};
use lavashell_core::scene::tree::SceneTree;
use lavashell_core::surface::SurfaceState;
use lavashell_core::units::{Density, DpExt};
use lavashell_platform::{NoControl, PainterSetup};
use lavashell_renderer::Painter;
use std::sync::mpsc;

const SURFACE_3: SurfaceId = SurfaceId::numbered(3);

type TestInput = RendererInput<NoControl, TestBackend>;

fn start(
    painter: Option<PainterSetup>,
) -> Result<
    (
        Renderer<NoControl, TestBackend>,
        mpsc::Receiver<RendererOutput>,
    ),
    TestError,
> {
    start_on(TestBackend::default(), painter)
}

fn start_on(
    backend: TestBackend,
    painter: Option<PainterSetup>,
) -> Result<
    (
        Renderer<NoControl, TestBackend>,
        mpsc::Receiver<RendererOutput>,
    ),
    TestError,
> {
    let (outputs, received) = mpsc::channel();
    let observer = move |output: RendererOutput| outputs.send(output).map_err(|_unsent| Closed);
    let setup = renderer_setup(painter);
    let clock = Arc::new(SystemClock::start());
    let observer = Box::new(observer);
    let renderer = Renderer::start(backend, setup, clock, observer)?;
    Ok((renderer, received))
}

fn empty_scene() -> Arc<BuiltSurface> {
    Arc::new(BuiltSurface {
        sequence: None,
        scene: SceneTree::default().snapshot(),
        state: SurfaceState::default(),
    })
}

fn viewport() -> Viewport {
    Viewport::new(Size::new(4.dp(), 4.dp()), Density::ONE)
}

fn scaled(scale: PixelScale) -> ScaledViewport {
    ScaledViewport {
        viewport: viewport(),
        scale,
    }
}

fn render_at(surface: u64, sequence: u64, scale: PixelScale) -> TestInput {
    RendererInput::Render {
        surface: SurfaceId::numbered(surface),
        time: FrameTime {
            sequence,
            ..FrameTime::default()
        },
        scaled_viewport: scaled(scale),
        built: empty_scene(),
    }
}

fn render(surface: u64, sequence: u64) -> TestInput {
    render_at(surface, sequence, PixelScale::SQUARE)
}

fn attach(surface: u64) -> TestInput {
    RendererInput::Surface(attachment(SurfaceId::numbered(surface), NoControl))
}

fn outline(surface: u64) -> TestInput {
    RendererInput::Outline {
        surface: SurfaceId::numbered(surface),
        outline: None,
    }
}

fn control(surface: u64) -> TestInput {
    RendererInput::Surface(SurfaceAttachment::Control {
        surface: SurfaceId::numbered(surface),
        message: (),
    })
}

fn detach(surface: u64) -> TestInput {
    RendererInput::Surface(SurfaceAttachment::Detach(SurfaceId::numbered(surface)))
}

fn drawn_outcome(
    outputs: &mpsc::Receiver<RendererOutput>,
) -> Result<Option<FrameOutcome>, mpsc::RecvError> {
    Ok(match outputs.recv()? {
        RendererOutput::Rendered(frame) => Some(frame.drawn.outcome),
        RendererOutput::Committed(_)
        | RendererOutput::Retired(_)
        | RendererOutput::SceneWake(_) => None,
    })
}

fn stream_task(task: impl FnOnce(&mut (), &Painter) + Send + 'static) -> TestInput {
    RendererInput::Streams(Box::new(task))
}

#[derive(Debug, PartialEq, Eq)]
enum Taken {
    Render(u64, u64),
    Outline(u64),
    Control(u64),
    CommitState(u64),
    AdvanceScene,
    Detach(u64),
    Attach,
    Streams,
    Stop,
}

impl Taken {
    fn of(input: &TestInput) -> Self {
        match input {
            RendererInput::Render { surface, time, .. } => {
                Self::Render(surface.get(), time.sequence)
            }
            RendererInput::Outline { surface, .. } => Self::Outline(surface.get()),
            RendererInput::Surface(SurfaceAttachment::Control { surface, .. }) => {
                Self::Control(surface.get())
            }
            RendererInput::CommitState { surface, .. } => Self::CommitState(surface.get()),
            RendererInput::AdvanceScene { .. } => Self::AdvanceScene,
            RendererInput::Surface(SurfaceAttachment::Detach(surface)) => {
                Self::Detach(surface.get())
            }
            RendererInput::Surface(SurfaceAttachment::Attach(_)) => Self::Attach,
            RendererInput::Streams(_) => Self::Streams,
            RendererInput::Stop => Self::Stop,
        }
    }
}

fn taken(inputs: impl IntoIterator<Item = TestInput>) -> Result<Vec<Taken>, Closed> {
    let (sender, receiver) = mailbox();
    for input in inputs {
        sender.push(input)?;
    }
    Ok(receiver.take()?.iter().map(Taken::of).collect())
}

#[test]
fn a_later_frame_or_outline_of_a_surface_replaces_one_not_handled_yet() -> TestResult {
    let inputs = [
        render(1, 1),
        outline(1),
        render(2, 1),
        render(1, 2),
        outline(1),
    ];
    assert_eq!(
        taken(inputs)?,
        [Taken::Render(1, 2), Taken::Outline(1), Taken::Render(2, 1)]
    );
    Ok(())
}

#[test]
fn a_message_a_commit_or_a_detach_keeps_the_frames_on_either_side() -> TestResult {
    let commit = RendererInput::CommitState {
        surface: SurfaceId::numbered(1),
        built: empty_scene(),
    };
    let inputs = [
        render(1, 1),
        control(1),
        render(1, 2),
        commit,
        render(1, 3),
        detach(1),
        render(1, 4),
    ];
    let expected = [
        Taken::Render(1, 1),
        Taken::Control(1),
        Taken::Render(1, 2),
        Taken::CommitState(1),
        Taken::Render(1, 3),
        Taken::Detach(1),
        Taken::Render(1, 4),
    ];
    assert_eq!(taken(inputs)?, expected);
    Ok(())
}

#[test]
fn a_stream_task_keeps_the_frames_on_either_side() -> TestResult {
    let inputs = [render(1, 1), stream_task(|(), _| {}), render(1, 2)];
    let expected = [Taken::Render(1, 1), Taken::Streams, Taken::Render(1, 2)];
    assert_eq!(taken(inputs)?, expected);
    Ok(())
}

#[test]
fn a_later_scene_advance_replaces_one_not_handled_yet() -> TestResult {
    let advance = || RendererInput::AdvanceScene(scaled(PixelScale::SQUARE));
    let inputs = [advance(), render(1, 1), advance()];
    assert_eq!(taken(inputs)?, [Taken::AdvanceScene, Taken::Render(1, 1)]);
    Ok(())
}

#[test]
fn the_scene_deadline_is_reported_only_when_an_input_changes_it() {
    let passed = Duration::from_secs(1);
    let later = passed + Duration::from_millis(16);
    assert!(scene_wake(Some(passed), Some(passed)).is_none());
    assert!(scene_wake(None, None).is_none());
    assert!(matches!(
        scene_wake(Some(passed), Some(later)),
        Some(RendererOutput::SceneWake(Some(wake))) if wake == later
    ));
    assert!(matches!(
        scene_wake(Some(passed), None),
        Some(RendererOutput::SceneWake(None))
    ));
}

#[test]
fn a_detached_surface_is_reported_after_the_inputs_sent_before_it() -> TestResult {
    let (mut renderer, outputs) = start(None)?;
    renderer.send(attach(3))?;
    renderer.send(control(3))?;
    renderer.send(detach(3))?;
    assert!(matches!(
        outputs.recv()?,
        RendererOutput::Retired(SURFACE_3)
    ));
    renderer.stop()?;
    Ok(())
}

#[test]
fn each_frame_is_drawn_at_the_scale_that_it_carries() -> TestResult {
    let (mut renderer, outputs) = start(None)?;
    renderer.send(attach(1))?;
    let wide = PixelScale::filling(viewport(), PixelSize::new(8, 4))?;
    for (sequence, scale) in [(1, wide), (2, PixelScale::SQUARE)] {
        renderer.send(render_at(1, sequence, scale))?;
        assert!(matches!(
            outputs.recv()?,
            RendererOutput::Rendered(frame)
                if frame.scaled_viewport.scale == scale && frame.contents == SurfaceContents::Current
        ));
    }
    renderer.stop()?;
    Ok(())
}

#[test]
fn a_stream_task_runs_on_the_renderer_with_its_streams() -> TestResult {
    let (mut renderer, _outputs) = start(None)?;
    let (ran, received) = mpsc::channel();
    renderer.send(stream_task(move |(), _| {
        let _test_waits_below = ran.send(());
    }))?;
    received.recv()?;
    renderer.stop()?;
    Ok(())
}

#[test]
fn a_failed_commit_ends_the_renderer_and_stop_returns_the_failure() -> TestResult {
    let (mut renderer, outputs) = start(None)?;
    let commit = RendererInput::CommitState {
        surface: SurfaceId::numbered(2),
        built: empty_scene(),
    };
    renderer.send(commit)?;
    assert!(matches!(
        renderer.stop(),
        Err(JoinError::Failed(RendererError::CommitState(
            ControlsError::UnknownSurface(surface)
        ))) if surface == SurfaceId::numbered(2)
    ));
    assert!(outputs.recv().is_err());
    Ok(())
}

#[test]
fn a_message_to_the_control_of_a_surface_without_one_ends_the_renderer_with_a_failure() -> TestResult
{
    let (mut renderer, outputs) = start(None)?;
    renderer.send(control(3))?;
    assert!(matches!(
        renderer.stop(),
        Err(JoinError::Failed(RendererError::UnknownSurface(SURFACE_3)))
    ));
    assert!(outputs.recv().is_err());
    Ok(())
}

#[test]
fn a_stopped_renderer_handles_no_more_inputs() -> TestResult {
    let (mut renderer, outputs) = start(None)?;
    renderer.stop()?;
    assert_eq!(renderer.send(detach(0)).err(), Some(RendererStopped));
    assert!(outputs.recv().is_err());
    Ok(())
}

#[test]
fn a_renderer_stops_while_a_link_from_a_platform_exists() -> TestResult {
    let (mut renderer, _outputs) = start(None)?;
    let link = renderer.attachments()?;
    renderer.stop()?;
    let detach = link.push(SurfaceAttachment::Detach(SurfaceId::numbered(0)));
    assert_eq!(detach, Err(Closed));
    Ok(())
}

#[test]
fn the_backend_presents_a_frame_at_the_time_its_surface_control_returns() -> TestResult {
    let (outputs, _received) = mpsc::channel();
    let observer = move |output: RendererOutput| outputs.send(output).map_err(|_unsent| Closed);
    let mut renderer = Renderer::start(
        TestBackend::default(),
        renderer_setup(None),
        Arc::new(SystemClock::start()),
        Box::new(observer),
    )?;
    let (presentations, requested) = mpsc::channel();
    let surface = SurfaceId::numbered(1);
    renderer.send(RendererInput::Surface(attachment(
        surface,
        PresentingAtFrameTime::new(presentations),
    )))?;
    let time = FrameTime {
        presentation: Duration::from_millis(2033),
        ..FrameTime::default()
    };
    renderer.send(RendererInput::Render {
        surface,
        time,
        scaled_viewport: scaled(PixelScale::SQUARE),
        built: empty_scene(),
    })?;
    assert_eq!(requested.recv()?, Some(time.presentation));
    renderer.stop()?;
    Ok(())
}

fn rendered_cpu_time(
    outputs: &mpsc::Receiver<RendererOutput>,
) -> Result<Result<Duration, ThreadCpuClockError>, TestError> {
    match outputs.recv()? {
        RendererOutput::Rendered(frame) => Ok(frame.cpu_time),
        RendererOutput::Committed(_)
        | RendererOutput::Retired(_)
        | RendererOutput::SceneWake(_) => Err(TestError::Missing("rendered frame")),
    }
}

#[test]
fn every_rendered_frame_carries_the_render_cpu_time_its_pacing_reads() -> TestResult {
    let (mut renderer, outputs) = start(None)?;
    renderer.send(attach(1))?;
    renderer.send(render(1, 1))?;
    assert!(rendered_cpu_time(&outputs)?.is_ok());
    renderer.stop()?;
    Ok(())
}

#[test]
fn a_surface_control_that_measures_gets_the_render_cpu_of_its_frame() -> TestResult {
    let (outputs, _received) = mpsc::channel();
    let observer = move |output: RendererOutput| outputs.send(output).map_err(|_unsent| Closed);
    let mut renderer = Renderer::start(
        TestBackend::default(),
        renderer_setup(None),
        Arc::new(SystemClock::start()),
        Box::new(observer),
    )?;
    let (measurements, measured) = mpsc::channel();
    let surface = SurfaceId::numbered(1);
    renderer.send(RendererInput::Surface(attachment(
        surface,
        MeasuringRenderCpu::new(measurements),
    )))?;
    renderer.send(RendererInput::Render {
        surface,
        time: FrameTime::default(),
        scaled_viewport: scaled(PixelScale::SQUARE),
        built: empty_scene(),
    })?;
    assert!(measured.recv()?.is_ok());
    renderer.stop()?;
    Ok(())
}

fn drawn_outcomes(
    renderer: &Renderer<NoControl, TestBackend>,
    outputs: &mpsc::Receiver<RendererOutput>,
    frames: impl IntoIterator<Item = (u64, u64)>,
) -> Result<Vec<Option<FrameOutcome>>, TestError> {
    (frames.into_iter())
        .map(|(surface, sequence)| {
            renderer.send(render(surface, sequence))?;
            Ok(drawn_outcome(outputs)?)
        })
        .collect()
}

#[test]
fn a_renderer_replaces_a_device_lost_after_a_shown_frame_and_attaches_the_surfaces_again()
-> TestResult {
    let (starts, started) = mpsc::channel();
    let backend = TestBackend::losing_device(DeviceLoss::AtFrame(2), starts);
    let (mut renderer, outputs) = start_on(backend, None)?;
    renderer.send(attach(1))?;
    let outcomes = drawn_outcomes(&renderer, &outputs, [(1, 1), (1, 2), (1, 3)])?;
    let expected = [
        FrameOutcome::Shown,
        FrameOutcome::Stale,
        FrameOutcome::Shown,
    ];
    assert_eq!(outcomes, expected.map(Some));
    assert_eq!(started.try_iter().count(), 2);
    renderer.stop()?;
    Ok(())
}

#[test]
fn a_renderer_replaces_a_device_lost_while_nothing_drew_before_it_attaches_a_surface() -> TestResult
{
    let (starts, started) = mpsc::channel();
    let backend = TestBackend::losing_device(DeviceLoss::AfterFrame(1), starts);
    let (mut renderer, outputs) = start_on(backend, None)?;
    renderer.send(attach(1))?;
    let shown_before = drawn_outcomes(&renderer, &outputs, [(1, 1)])?;
    renderer.send(attach(2))?;
    let shown_after = drawn_outcomes(&renderer, &outputs, [(2, 2), (1, 3)])?;
    assert_eq!(shown_before, [Some(FrameOutcome::Shown)]);
    assert_eq!(shown_after, [Some(FrameOutcome::Shown); 2]);
    assert_eq!(started.try_iter().count(), 2);
    renderer.stop()?;
    Ok(())
}

#[test]
fn a_renderer_replaces_a_device_lost_after_a_shown_frame_when_the_scene_advances() -> TestResult {
    let (starts, started) = mpsc::channel();
    let backend = TestBackend::losing_device(DeviceLoss::AfterFrame(1), starts);
    let (mut renderer, outputs) = start_on(backend, None)?;
    renderer.send(attach(1))?;
    let shown_before = drawn_outcomes(&renderer, &outputs, [(1, 1)])?;
    renderer.send(RendererInput::AdvanceScene(scaled(PixelScale::SQUARE)))?;
    let shown_after = drawn_outcomes(&renderer, &outputs, [(1, 2)])?;
    assert_eq!(
        [shown_before, shown_after],
        [[Some(FrameOutcome::Shown)]; 2]
    );
    assert_eq!(started.try_iter().count(), 2);
    renderer.stop()?;
    Ok(())
}

#[test]
fn a_device_lost_before_any_shown_frame_ends_the_renderer() -> TestResult {
    let (starts, _started) = mpsc::channel();
    let backend = TestBackend::losing_device(DeviceLoss::AtFrame(1), starts);
    let (mut renderer, _outputs) = start_on(backend, None)?;
    renderer.send(attach(1))?;
    renderer.send(render(1, 1))?;
    assert!(matches!(
        renderer.stop(),
        Err(JoinError::Failed(RendererError::Draw(
            TestRendererError::DeviceLost
        )))
    ));
    Ok(())
}
