// SPDX-License-Identifier: GPL-3.0-only
use crate::{
    Attach, Backend, CommitOutcome, Drawn, FrameOutcome, PresentFrame, Reattach, RendererBackend,
    RendererSetup, StreamTask, SurfaceContents, SurfaceControl, SurfaceRenderer,
};
use erased_renderer::ErasedRenderer;
use lavashell_core::frame::{FrameTime, ThreadCpuClockError};
use lavashell_core::geometry::ScaledViewport;
use lavashell_core::scene::tree::SceneSnapshot;
use lavashell_core::surface::{SurfaceId, SurfaceState};
use lavashell_draw::{PathData, ReadbackPixels, ReadbackRequest};
use lavashell_error_chain::erased_failure::ErasedCause;
use lavashell_platform_native_window::NativeWindow;
use lavashell_renderer::RendererFailure;
use std::sync::{Arc, mpsc};
use std::time::Duration;

mod erased_attachments;
mod erased_renderer;

pub(crate) use erased_attachments::erase_controls_in;

trait NativeWindowRenderer:
    SurfaceRenderer<
        AnyControl,
        Arc<dyn NativeWindow>,
        (),
        Error = RendererFailure,
        DrawError = RendererFailure,
        CommitError = RendererFailure,
        CarriedStreams = (),
    >
{
    fn into_boxed_reattachments(
        self: Box<Self>,
    ) -> Vec<Reattach<AnyControl, Arc<dyn NativeWindow>>>;
}

impl<R> NativeWindowRenderer for R
where
    R: SurfaceRenderer<
            AnyControl,
            Arc<dyn NativeWindow>,
            (),
            Error = RendererFailure,
            DrawError = RendererFailure,
            CommitError = RendererFailure,
            CarriedStreams = (),
        >,
{
    fn into_boxed_reattachments(
        self: Box<Self>,
    ) -> Vec<Reattach<AnyControl, Arc<dyn NativeWindow>>> {
        (*self).into_reattachments()
    }
}

type StartRenderer =
    Box<dyn Fn(&RendererSetup) -> Result<Box<dyn NativeWindowRenderer>, RendererFailure> + Send>;

pub struct RegisteredBackend {
    shows_scene: bool,
    start: StartRenderer,
}

impl RegisteredBackend {
    pub fn new<B, W>(backend: B, window: W) -> Self
    where
        B: RendererBackend<AnyControl, StartError: ErasedCause>,
        B::Renderer: SurfaceRenderer<
                AnyControl,
                B::Surface,
                B::Streams,
                Error: ErasedCause,
                DrawError: ErasedCause,
                CommitError: ErasedCause,
                CarriedStreams = (),
            >,
        W: Fn(Arc<dyn NativeWindow>) -> B::Surface + Clone + Send + 'static,
    {
        Self {
            shows_scene: backend.shows_scene(),
            start: Box::new(move |setup| {
                let renderer = backend.start(setup).map_err(RendererFailure::of)?;
                Ok(Box::new(ErasedRenderer::<B, W>::new(
                    renderer,
                    window.clone(),
                )))
            }),
        }
    }
}

impl Backend for RegisteredBackend {
    type Surface = Arc<dyn NativeWindow>;
    type Streams = ();

    fn shows_scene(&self) -> bool {
        self.shows_scene
    }
}

impl RendererBackend<AnyControl> for RegisteredBackend {
    type Renderer = RegisteredRenderer;
    type StartError = RendererFailure;

    fn start(&self, setup: &RendererSetup) -> Result<RegisteredRenderer, RendererFailure> {
        Ok(RegisteredRenderer {
            renderer: (self.start)(setup)?,
        })
    }
}

pub struct RegisteredRenderer {
    renderer: Box<dyn NativeWindowRenderer>,
}

impl SurfaceRenderer<AnyControl, Arc<dyn NativeWindow>, ()> for RegisteredRenderer {
    type Error = RendererFailure;
    type DrawError = RendererFailure;
    type CommitError = RendererFailure;
    type CarriedStreams = ();

    fn attach(
        &mut self,
        attach: Attach<AnyControl, Arc<dyn NativeWindow>>,
    ) -> Result<(), RendererFailure> {
        self.renderer.attach(attach)
    }

    fn into_reattachments(self) -> Vec<Reattach<AnyControl, Arc<dyn NativeWindow>>> {
        self.renderer.into_boxed_reattachments()
    }

    fn take_streams(&mut self) {
        self.renderer.take_streams();
    }

    fn adopt_streams(&mut self, streams: ()) {
        self.renderer.adopt_streams(streams);
    }

    fn retire(&mut self, surface: SurfaceId) -> Option<AnyControl> {
        self.renderer.retire(surface)
    }

    fn control_mut(&mut self, surface: SurfaceId) -> Option<&mut AnyControl> {
        self.renderer.control_mut(surface)
    }

    fn set_outline(
        &mut self,
        surface: SurfaceId,
        outline: Option<PathData>,
    ) -> Result<(), RendererFailure> {
        self.renderer.set_outline(surface, outline)
    }

    fn run_on_streams(&mut self, task: StreamTask<()>) {
        self.renderer.run_on_streams(task);
    }

    fn scene_deadline(&self) -> Option<Duration> {
        self.renderer.scene_deadline()
    }

    fn advance_scene(
        &mut self,
        scaled_viewport: ScaledViewport,
        now: Duration,
    ) -> Result<(), RendererFailure> {
        self.renderer.advance_scene(scaled_viewport, now)
    }

    fn draw(
        &mut self,
        surface: SurfaceId,
        frame: PresentFrame<'_>,
        snapshot: &SceneSnapshot,
    ) -> Result<Drawn, RendererFailure> {
        self.renderer.draw(surface, frame, snapshot)
    }

    fn contents(
        &self,
        surface: SurfaceId,
        scaled_viewport: ScaledViewport,
    ) -> Result<SurfaceContents, RendererFailure> {
        self.renderer.contents(surface, scaled_viewport)
    }

    fn commit_state(
        &mut self,
        surface: SurfaceId,
        state: &SurfaceState,
    ) -> Result<CommitOutcome, RendererFailure> {
        self.renderer.commit_state(surface, state)
    }

    fn device_lost(&mut self) -> bool {
        self.renderer.device_lost()
    }
}

pub struct AnyControl(Box<dyn SurfaceControl<Error = RendererFailure, Message = QueuedMessage>>);

pub struct QueuedMessage;

impl AnyControl {
    fn with_messages<C: SurfaceControl>(control: C) -> (Self, mpsc::Sender<C::Message>) {
        let (sender, messages) = mpsc::channel();
        (Self(Box::new(Erased { control, messages })), sender)
    }
}

impl SurfaceControl for AnyControl {
    type Error = RendererFailure;
    type Message = QueuedMessage;

    fn receive(&mut self, queued: QueuedMessage) {
        self.0.receive(queued);
    }

    fn presentation_time(&self, frame: &FrameTime) -> Option<Duration> {
        self.0.presentation_time(frame)
    }

    fn prepare(&mut self, frame: &PresentFrame) -> Result<(), RendererFailure> {
        self.0.prepare(frame)
    }

    fn before_present(&mut self, frame: &PresentFrame) {
        self.0.before_present(frame);
    }

    fn readback(&self) -> ReadbackRequest {
        self.0.readback()
    }

    fn painted(
        &mut self,
        frame: &PresentFrame,
        pixels: &ReadbackPixels,
    ) -> Result<(), RendererFailure> {
        self.0.painted(frame, pixels)
    }

    fn after_present(&mut self, outcome: FrameOutcome) {
        self.0.after_present(outcome);
    }

    fn measured(&mut self, render_cpu: Result<Duration, ThreadCpuClockError>) {
        self.0.measured(render_cpu);
    }

    fn commit_state(&mut self, state: &SurfaceState) -> Result<CommitOutcome, RendererFailure> {
        self.0.commit_state(state)
    }
}

struct Erased<C: SurfaceControl> {
    control: C,
    messages: mpsc::Receiver<C::Message>,
}

impl<C: SurfaceControl> SurfaceControl for Erased<C> {
    type Error = RendererFailure;
    type Message = QueuedMessage;

    fn receive(&mut self, QueuedMessage: QueuedMessage) {
        for message in self.messages.try_iter() {
            self.control.receive(message);
        }
    }

    fn presentation_time(&self, frame: &FrameTime) -> Option<Duration> {
        self.control.presentation_time(frame)
    }

    fn prepare(&mut self, frame: &PresentFrame) -> Result<(), RendererFailure> {
        self.control.prepare(frame).map_err(RendererFailure::of)
    }

    fn before_present(&mut self, frame: &PresentFrame) {
        self.control.before_present(frame);
    }

    fn readback(&self) -> ReadbackRequest {
        self.control.readback()
    }

    fn painted(
        &mut self,
        frame: &PresentFrame,
        pixels: &ReadbackPixels,
    ) -> Result<(), RendererFailure> {
        self.control
            .painted(frame, pixels)
            .map_err(RendererFailure::of)
    }

    fn after_present(&mut self, outcome: FrameOutcome) {
        self.control.after_present(outcome);
    }

    fn measured(&mut self, render_cpu: Result<Duration, ThreadCpuClockError>) {
        self.control.measured(render_cpu);
    }

    fn commit_state(&mut self, state: &SurfaceState) -> Result<CommitOutcome, RendererFailure> {
        self.control
            .commit_state(state)
            .map_err(RendererFailure::of)
    }
}

#[cfg(test)]
mod tests;
