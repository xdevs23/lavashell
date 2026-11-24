// SPDX-License-Identifier: GPL-3.0-only
use crate::TestPlatform;
use lavashell_core::geometry::{PixelSize, ScaledViewport};
use lavashell_core::scene::tree::SceneSnapshot;
use lavashell_core::surface::{SurfaceId, SurfaceState};
use lavashell_core::units::NumberError;
use lavashell_platform::{
    Attach, Backend, Drawn, FrameOutcome, HeadlessRendererBackend, PresentFrame, Reattach,
    RendererBackend, RendererSetup, StreamTask, SurfaceContents, SurfaceControl, SurfaceRenderer,
};
use lavashell_renderer::Painter;
use lavashell_renderer::skia::{self, Path};
use lavashell_renderer::text::TextRendering;
use std::collections::BTreeMap;
use std::collections::btree_map::Entry;
use std::time::Duration;

pub(crate) type TestPlatformWithoutDrawing = TestPlatform<TestBackend>;

pub(crate) struct TestBackend;

impl Backend for TestBackend {
    type Surface = ();
    type Streams = ();
}

impl HeadlessRendererBackend for TestBackend {
    fn create() -> Option<Self> {
        Some(Self)
    }

    fn create_surface() {}
}

impl RendererBackend for TestBackend {
    type Renderer<C: SurfaceControl> = TestRenderer<C>;
    type StartError = lavashell_renderer::Error;

    fn shows_scene(&self) -> bool {
        false
    }

    fn start<C: SurfaceControl>(
        &self,
        setup: &RendererSetup,
    ) -> Result<TestRenderer<C>, lavashell_renderer::Error> {
        Ok(TestRenderer {
            painter: setup.painter_without_device()?,
            surfaces: BTreeMap::new(),
        })
    }
}

#[derive(Debug, thiserror::Error)]
pub(crate) enum TestRendererError<E> {
    #[error("the surface {0:?} is attached already")]
    AttachedTwice(SurfaceId),
    #[error("the surface {0:?} is not attached")]
    UnknownSurface(SurfaceId),
    #[error("the frame of the surface {surface:?} has no buffer size")]
    BufferSize {
        surface: SurfaceId,
        #[source]
        source: NumberError,
    },
    #[error("cannot make a blank {size:?} canvas for the surface {surface:?}")]
    BlankCanvas { surface: SurfaceId, size: PixelSize },
    #[error("the control of a surface failed to take its painted frame")]
    Painted(#[source] E),
    #[error("the control of a surface failed to commit its state")]
    CommitState(#[source] E),
}

struct AttachedSurface<C> {
    attach: Attach<C, ()>,
    outline: Option<Path>,
    drawn: Option<ScaledViewport>,
}

pub(crate) struct TestRenderer<C> {
    painter: Painter,
    surfaces: BTreeMap<SurfaceId, AttachedSurface<C>>,
}

impl<C: SurfaceControl> TestRenderer<C> {
    fn attached(
        &mut self,
        surface: SurfaceId,
    ) -> Result<&mut AttachedSurface<C>, TestRendererError<C::Error>> {
        (self.surfaces.get_mut(&surface)).ok_or(TestRendererError::UnknownSurface(surface))
    }
}

impl<C: SurfaceControl> SurfaceRenderer<C, (), ()> for TestRenderer<C> {
    type Error = TestRendererError<C::Error>;
    type DrawError = TestRendererError<C::Error>;
    type CommitError = TestRendererError<C::Error>;

    fn text_rendering(&self) -> TextRendering {
        self.painter.text_rendering()
    }

    fn attach(&mut self, attach: Attach<C, ()>) -> Result<(), TestRendererError<C::Error>> {
        let Entry::Vacant(entry) = self.surfaces.entry(attach.surface) else {
            return Err(TestRendererError::AttachedTwice(attach.surface));
        };
        let _attached_surface_is_not_needed = entry.insert(AttachedSurface {
            attach,
            outline: None,
            drawn: None,
        });
        Ok(())
    }

    fn into_reattachments(self) -> Vec<Reattach<C, ()>> {
        (self.surfaces.into_values())
            .map(|attached| Reattach {
                attach: attached.attach,
                outline: attached.outline,
            })
            .collect()
    }

    fn carry_over_streams(&mut self, _: &mut Self) {}

    fn retire(&mut self, surface: SurfaceId) -> Option<C> {
        (self.surfaces.remove(&surface)).map(|attached| attached.attach.control)
    }

    fn control_mut(&mut self, surface: SurfaceId) -> Option<&mut C> {
        (self.surfaces.get_mut(&surface)).map(|attached| &mut attached.attach.control)
    }

    fn set_outline(
        &mut self,
        surface: SurfaceId,
        outline: Option<Path>,
    ) -> Result<(), TestRendererError<C::Error>> {
        self.attached(surface)?.outline = outline;
        Ok(())
    }

    fn run_on_streams(&mut self, task: StreamTask<()>) {
        task(&mut (), &self.painter);
    }

    fn scene_deadline(&self) -> Option<Duration> {
        None
    }

    fn advance_scene(
        &mut self,
        _: ScaledViewport,
        _: Duration,
    ) -> Result<(), TestRendererError<C::Error>> {
        Ok(())
    }

    fn draw(
        &mut self,
        surface: SurfaceId,
        frame: PresentFrame<'_>,
        _: &SceneSnapshot,
    ) -> Result<Drawn, TestRendererError<C::Error>> {
        let mut canvas = create_blank_canvas(surface, frame.scaled_viewport)?;
        let attached = self.attached(surface)?;
        let control = &mut attached.attach.control;
        (control.painted(&frame, canvas.canvas())).map_err(TestRendererError::Painted)?;
        control.after_present(FrameOutcome::Shown);
        attached.drawn = Some(frame.scaled_viewport);
        Ok(Drawn::unmeasured(FrameOutcome::Shown))
    }

    fn contents(
        &self,
        surface: SurfaceId,
        viewport: ScaledViewport,
    ) -> Result<SurfaceContents, TestRendererError<C::Error>> {
        let drawn = (self.surfaces.get(&surface)).and_then(|attached| attached.drawn);
        Ok(if drawn == Some(viewport) {
            SurfaceContents::Current
        } else {
            SurfaceContents::Outdated
        })
    }

    fn commit_state(
        &mut self,
        surface: SurfaceId,
        state: &SurfaceState,
    ) -> Result<(), TestRendererError<C::Error>> {
        (self.attached(surface)?.attach.control.commit_state(state))
            .map_err(TestRendererError::CommitState)
    }

    fn device_lost(&mut self) -> bool {
        false
    }
}

fn create_blank_canvas<E>(
    surface: SurfaceId,
    viewport: ScaledViewport,
) -> Result<skia::Surface, TestRendererError<E>> {
    let size = (viewport.buffer_size())
        .map_err(|source| TestRendererError::BufferSize { surface, source })?;
    (size.signed())
        .and_then(skia::surfaces::raster_n32_premul)
        .ok_or(TestRendererError::BlankCanvas { surface, size })
}
