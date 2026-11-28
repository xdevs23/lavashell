// SPDX-License-Identifier: GPL-3.0-only
use crate::{
    AnyControl, Attach, Drawn, PresentFrame, Reattach, RendererBackend, StreamTask,
    SurfaceContents, SurfaceRenderer,
};
use lavashell_core::geometry::ScaledViewport;
use lavashell_core::scene::tree::SceneSnapshot;
use lavashell_core::surface::{SurfaceId, SurfaceState};
use lavashell_error_chain::erased_failure::ErasedCause;
use lavashell_platform_native_window::NativeWindow;
use lavashell_renderer::RendererFailure;
use lavashell_renderer::skia::Path;
use lavashell_renderer::text::TextRendering;
use std::collections::BTreeMap;
use std::sync::Arc;
use std::time::Duration;

pub(super) struct ErasedRenderer<B: RendererBackend, W> {
    renderer: B::Renderer<AnyControl>,
    window: W,
    native_windows: BTreeMap<SurfaceId, Arc<dyn NativeWindow>>,
}

impl<B: RendererBackend, W> ErasedRenderer<B, W> {
    pub(super) fn new(renderer: B::Renderer<AnyControl>, window: W) -> Self {
        Self {
            renderer,
            window,
            native_windows: BTreeMap::new(),
        }
    }
}

impl<B, W> SurfaceRenderer<AnyControl, Arc<dyn NativeWindow>, ()> for ErasedRenderer<B, W>
where
    B: RendererBackend,
    B::Renderer<AnyControl>: SurfaceRenderer<
            AnyControl,
            B::Surface,
            B::Streams,
            Error: ErasedCause,
            DrawError: ErasedCause,
            CommitError: ErasedCause,
        >,
    W: Fn(Arc<dyn NativeWindow>) -> B::Surface,
{
    type Error = RendererFailure;
    type DrawError = RendererFailure;
    type CommitError = RendererFailure;

    fn text_rendering(&self) -> TextRendering {
        self.renderer.text_rendering()
    }

    fn attach(
        &mut self,
        attach: Attach<AnyControl, Arc<dyn NativeWindow>>,
    ) -> Result<(), RendererFailure> {
        let (surface, native_window) = (attach.surface, Arc::clone(&attach.window));
        self.renderer
            .attach(attach.map_window(&self.window))
            .map_err(RendererFailure::of)?;
        let _replaced_window_is_not_needed = self.native_windows.insert(surface, native_window);
        Ok(())
    }

    fn into_reattachments(mut self) -> Vec<Reattach<AnyControl, Arc<dyn NativeWindow>>> {
        (self.renderer.into_reattachments().into_iter())
            .filter_map(|Reattach { attach, outline }| {
                let native_window = self.native_windows.remove(&attach.surface)?;
                let attach = attach.map_window(|_backend_surface| native_window);
                Some(Reattach { attach, outline })
            })
            .collect()
    }

    fn carry_over_streams(&mut self, lost: &mut Self) {
        self.renderer.carry_over_streams(&mut lost.renderer);
    }

    fn retire(&mut self, surface: SurfaceId) -> Option<AnyControl> {
        let _retired_window_is_not_needed = self.native_windows.remove(&surface);
        self.renderer.retire(surface)
    }

    fn control_mut(&mut self, surface: SurfaceId) -> Option<&mut AnyControl> {
        self.renderer.control_mut(surface)
    }

    fn set_outline(
        &mut self,
        surface: SurfaceId,
        outline: Option<Path>,
    ) -> Result<(), RendererFailure> {
        self.renderer
            .set_outline(surface, outline)
            .map_err(RendererFailure::of)
    }

    fn run_on_streams(&mut self, task: StreamTask<()>) {
        self.renderer.run_on_streams(Box::new(
            |_streams_kept_from_registered_renderers, painter| {
                task(&mut (), painter);
            },
        ));
    }

    fn scene_deadline(&self) -> Option<Duration> {
        self.renderer.scene_deadline()
    }

    fn advance_scene(
        &mut self,
        scaled_viewport: ScaledViewport,
        now: Duration,
    ) -> Result<(), RendererFailure> {
        self.renderer
            .advance_scene(scaled_viewport, now)
            .map_err(RendererFailure::of)
    }

    fn draw(
        &mut self,
        surface: SurfaceId,
        frame: PresentFrame<'_>,
        snapshot: &SceneSnapshot,
    ) -> Result<Drawn, RendererFailure> {
        self.renderer
            .draw(surface, frame, snapshot)
            .map_err(RendererFailure::of)
    }

    fn contents(
        &self,
        surface: SurfaceId,
        scaled_viewport: ScaledViewport,
    ) -> Result<SurfaceContents, RendererFailure> {
        self.renderer
            .contents(surface, scaled_viewport)
            .map_err(RendererFailure::of)
    }

    fn commit_state(
        &mut self,
        surface: SurfaceId,
        state: &SurfaceState,
    ) -> Result<(), RendererFailure> {
        self.renderer
            .commit_state(surface, state)
            .map_err(RendererFailure::of)
    }

    fn device_lost(&mut self) -> bool {
        self.renderer.device_lost()
    }
}
