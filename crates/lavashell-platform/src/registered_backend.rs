// SPDX-License-Identifier: GPL-3.0-only
use crate::{
    Attach, Backend, Drawn, FrameOutcome, PresentFrame, Reattach, RendererBackend, RendererSetup,
    StreamTask, SurfaceContents, SurfaceControl, SurfaceRenderer,
};
use erased_renderer::ErasedRenderer;
use lavashell_core::frame::FrameTime;
use lavashell_core::geometry::ScaledViewport;
use lavashell_core::scene::tree::SceneSnapshot;
use lavashell_core::surface::{SurfaceId, SurfaceState};
use lavashell_error_chain::erased_failure::ErasedCause;
use lavashell_platform_native_window::NativeWindow;
use lavashell_renderer::RendererFailure;
use lavashell_renderer::skia::{Canvas, Path};
use lavashell_renderer::text::TextRendering;
use std::any::Any;
use std::convert;
use std::marker::PhantomData;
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
    >
{
    fn into_boxed_reattachments(
        self: Box<Self>,
    ) -> Vec<Reattach<AnyControl, Arc<dyn NativeWindow>>>;

    fn carry_over_streams_of(&mut self, lost: &mut dyn NativeWindowRenderer);

    fn as_any_mut(&mut self) -> &mut dyn Any;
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
        > + 'static,
{
    fn into_boxed_reattachments(
        self: Box<Self>,
    ) -> Vec<Reattach<AnyControl, Arc<dyn NativeWindow>>> {
        (*self).into_reattachments()
    }

    fn carry_over_streams_of(&mut self, lost: &mut dyn NativeWindowRenderer) {
        if let Some(lost) = lost.as_any_mut().downcast_mut::<Self>() {
            self.carry_over_streams(lost);
        }
    }

    fn as_any_mut(&mut self) -> &mut dyn Any {
        self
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
        B: RendererBackend<StartError: ErasedCause>,
        B::Renderer<AnyControl>: SurfaceRenderer<
                AnyControl,
                B::Surface,
                B::Streams,
                Error: ErasedCause,
                DrawError: ErasedCause,
                CommitError: ErasedCause,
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
}

impl RendererBackend for RegisteredBackend {
    type Renderer<C: SurfaceControl> = RegisteredRenderer<C>;
    type StartError = RendererFailure;

    fn shows_scene(&self) -> bool {
        self.shows_scene
    }

    fn start<C: SurfaceControl>(
        &self,
        setup: &RendererSetup,
    ) -> Result<RegisteredRenderer<C>, RendererFailure> {
        Ok(RegisteredRenderer {
            renderer: (self.start)(setup)?,
            control: PhantomData,
        })
    }
}

pub struct RegisteredRenderer<C> {
    renderer: Box<dyn NativeWindowRenderer>,
    control: PhantomData<fn() -> C>,
}

impl<C: SurfaceControl> SurfaceRenderer<C, Arc<dyn NativeWindow>, ()> for RegisteredRenderer<C> {
    type Error = RendererFailure;
    type DrawError = RendererFailure;
    type CommitError = RendererFailure;

    fn text_rendering(&self) -> TextRendering {
        self.renderer.text_rendering()
    }

    fn attach(&mut self, attach: Attach<C, Arc<dyn NativeWindow>>) -> Result<(), RendererFailure> {
        self.renderer.attach(attach.map_control(AnyControl::new))
    }

    fn into_reattachments(self) -> Vec<Reattach<C, Arc<dyn NativeWindow>>> {
        (self.renderer.into_boxed_reattachments().into_iter())
            .filter_map(|Reattach { attach, outline }| {
                let attach = attach.try_map_control(AnyControl::into_inner)?;
                Some(Reattach { attach, outline })
            })
            .collect()
    }

    fn carry_over_streams(&mut self, lost: &mut Self) {
        self.renderer.carry_over_streams_of(&mut *lost.renderer);
    }

    fn retire(&mut self, surface: SurfaceId) -> Option<C> {
        self.renderer
            .retire(surface)
            .and_then(AnyControl::into_inner)
    }

    fn control_mut(&mut self, surface: SurfaceId) -> Option<&mut C> {
        (self.renderer.control_mut(surface)).and_then(AnyControl::downcast_mut)
    }

    fn set_outline(
        &mut self,
        surface: SurfaceId,
        outline: Option<Path>,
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
    ) -> Result<(), RendererFailure> {
        self.renderer.commit_state(surface, state)
    }

    fn device_lost(&mut self) -> bool {
        self.renderer.device_lost()
    }
}

pub struct AnyControl(Box<dyn ErasedControl>);

pub struct QueuedMessage;

impl AnyControl {
    fn with_messages<C: SurfaceControl>(control: C) -> (Self, mpsc::Sender<C::Message>) {
        let (sender, messages) = mpsc::channel();
        (Self(Box::new(Erased { control, messages })), sender)
    }

    fn new<C: SurfaceControl>(control: C) -> Self {
        let keep: fn(Self) -> Self = convert::identity;
        let erase: fn(C) -> Self = |control| Self::with_messages(control).0;
        passed_through_or(keep, erase)(control)
    }

    fn into_inner<C: SurfaceControl>(self) -> Option<C> {
        let keep: fn(Self) -> Option<Self> = Some;
        let unwrap: fn(Self) -> Option<C> = |control| {
            let erased: Box<Erased<C>> = control.0.into_any().downcast().ok()?;
            Some(erased.control)
        };
        passed_through_or(keep, unwrap)(self)
    }

    fn downcast_mut<C: SurfaceControl>(&mut self) -> Option<&mut C> {
        let keep: for<'a> fn(&'a mut Self) -> Option<&'a mut Self> = |control| Some(control);
        let unwrap: for<'a> fn(&'a mut Self) -> Option<&'a mut C> = |control| {
            let erased: &mut Erased<C> = control.0.as_any_mut().downcast_mut()?;
            Some(&mut erased.control)
        };
        passed_through_or(keep, unwrap)(self)
    }
}

fn passed_through_or<F: Copy + 'static>(passing_through: impl Any, erasing: F) -> F {
    (&passing_through as &dyn Any)
        .downcast_ref()
        .copied()
        .unwrap_or(erasing)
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

    fn painted(&mut self, frame: &PresentFrame, canvas: &Canvas) -> Result<(), RendererFailure> {
        self.0.painted(frame, canvas)
    }

    fn after_present(&mut self, outcome: FrameOutcome) {
        self.0.after_present(outcome);
    }

    fn measured(&mut self, render_cpu: Option<Duration>) {
        self.0.measured(render_cpu);
    }

    fn commit_state(&mut self, state: &SurfaceState) -> Result<(), RendererFailure> {
        self.0.commit_state(state)
    }
}

trait ErasedControl: SurfaceControl<Error = RendererFailure, Message = QueuedMessage> {
    fn as_any_mut(&mut self) -> &mut dyn Any;

    fn into_any(self: Box<Self>) -> Box<dyn Any>;
}

struct Erased<C: SurfaceControl> {
    control: C,
    messages: mpsc::Receiver<C::Message>,
}

impl<C: SurfaceControl> ErasedControl for Erased<C> {
    fn as_any_mut(&mut self) -> &mut dyn Any {
        self
    }

    fn into_any(self: Box<Self>) -> Box<dyn Any> {
        self
    }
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

    fn painted(&mut self, frame: &PresentFrame, canvas: &Canvas) -> Result<(), RendererFailure> {
        self.control
            .painted(frame, canvas)
            .map_err(RendererFailure::of)
    }

    fn after_present(&mut self, outcome: FrameOutcome) {
        self.control.after_present(outcome);
    }

    fn measured(&mut self, render_cpu: Option<Duration>) {
        self.control.measured(render_cpu);
    }

    fn commit_state(&mut self, state: &SurfaceState) -> Result<(), RendererFailure> {
        self.control
            .commit_state(state)
            .map_err(RendererFailure::of)
    }
}

#[cfg(test)]
mod tests;
