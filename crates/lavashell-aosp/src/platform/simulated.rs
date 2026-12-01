// SPDX-License-Identifier: GPL-3.0-only

mod image;
mod importer;
pub mod ndk;
mod reader;
mod simulation;
mod test_error;

use ash::khr::android_surface;
use ash::vk;
pub(crate) use image::{HardwareBufferFormat, HardwareBufferUsage};
pub(crate) use importer::{
    Completion, ForeignImport, ForeignImporter, HardwareBufferMemory, PropertiesError,
    ReleaseError, SampledMemory,
};
use lavashell_actor::lock_ignoring_poison;
use lavashell_core::prelude::PixelSize;
use lavashell_draw::{
    CanvasBackend, ExternalPixels, HostTarget, ImageHandle, OutputColorSpace, PixelExtent,
    ReadbackRequest, select_backend,
};
use lavashell_platform::{FrameOutcome, SurfaceContents};
pub(crate) use lavashell_renderer::Sampling;
use lavashell_renderer::{BoundImport, DamageMode, FrameRequest, Painter, SurfacePaint};
use lavashell_renderer_vulkan::{
    Error as RendererError, HeadlessPresentation, VulkanBackend, VulkanWindow,
};
use lavashell_store::Store;
use lavashell_vulkan::{Instance, Window};
use reader::Queue;
pub(crate) use reader::{Buffer, Event as StreamEvent, Producer, Writing};
pub(crate) use simulation::Simulation;
use std::cell::{Cell, RefCell};
use std::convert::Infallible;
use std::rc::Rc;
use std::sync::{Arc, Mutex};
pub(crate) use test_error::TestError;

#[derive(Default)]
pub(crate) struct Gpu {
    pub lost: Cell<bool>,
    pub fails_release: Cell<bool>,
    pub fails_completion: Cell<bool>,
    pub fails_fence_copy: Cell<bool>,
    pub busy: Cell<bool>,
    pub sampler_ycbcr_conversion: Cell<bool>,
    pub display_timing: Cell<bool>,
    pub pending: Cell<bool>,
}

impl Gpu {
    fn reachable(&self) -> Result<(), lavashell_vulkan::Error> {
        if self.lost.get() {
            return Err(lavashell_vulkan::Error::WaitIdle(
                vk::Result::ERROR_DEVICE_LOST,
            ));
        }
        Ok(())
    }
}

thread_local! {
    pub(crate) static GPU: RefCell<Rc<Gpu>> = RefCell::default();
}

const WINDOW_SIZE_FAILURE: (i32, i32) = (-1, -1);

pub(crate) const SIDE: i32 = 16;
pub(crate) const SURFACE_SIZE: PixelSize = PixelSize::new(SIDE_LENGTH, SIDE_LENGTH);
const SIDE_LENGTH: u32 = {
    assert!(SIDE >= 0);
    SIDE.cast_unsigned()
};

pub(crate) struct DisplaySurface(Arc<Mutex<(i32, i32)>>);

impl DisplaySurface {
    pub fn new(width: i32, height: i32) -> Self {
        Self(Arc::new(Mutex::new((width, height))))
    }

    pub fn window(&self) -> NativeWindow {
        NativeWindow(Surface::Display(self.0.clone()))
    }

    pub fn resize(&self, width: i32, height: i32) {
        *lock_ignoring_poison(&self.0) = (width, height);
    }
}

#[derive(Clone)]
pub struct NativeWindow(Surface);

#[derive(Clone)]
enum Surface {
    Display(Arc<Mutex<(i32, i32)>>),
    Reader { key: usize, size: PixelSize },
}

impl NativeWindow {
    pub(crate) fn of_reader(queue: &Queue) -> Self {
        Self(Surface::Reader {
            key: queue.key,
            size: queue.size,
        })
    }

    pub(crate) fn reader(&self) -> Option<usize> {
        match self.0 {
            Surface::Reader { key, .. } => Some(key),
            Surface::Display(_) => None,
        }
    }

    fn lengths(&self) -> (i32, i32) {
        match &self.0 {
            Surface::Display(lengths) => *lock_ignoring_poison(lengths),
            Surface::Reader { size, .. } => size.signed().unwrap_or(WINDOW_SIZE_FAILURE),
        }
    }

    pub fn width(&self) -> i32 {
        self.lengths().0
    }

    pub fn height(&self) -> i32 {
        self.lengths().1
    }
}

impl PartialEq for NativeWindow {
    fn eq(&self, other: &Self) -> bool {
        match (&self.0, &other.0) {
            (Surface::Display(one), Surface::Display(other)) => Arc::ptr_eq(one, other),
            (Surface::Reader { key: one, .. }, Surface::Reader { key: other, .. }) => one == other,
            (Surface::Display(_), Surface::Reader { .. })
            | (Surface::Reader { .. }, Surface::Display(_)) => false,
        }
    }
}

struct SimulatedWindow;

// SAFETY: The trait is unsafe because a `Surface` destroys the handle that `create_surface` returns. This
// `create_surface` returns no handle, so no surface can outlive a native window.
unsafe impl Window for SimulatedWindow {
    fn create_surface(&self, _: &Instance) -> Result<vk::SurfaceKHR, lavashell_vulkan::Error> {
        Err(lavashell_vulkan::Error::MissingExtension(
            android_surface::NAME,
        ))
    }
}

pub(crate) fn vulkan_window(_: &crate::NativeWindow) -> VulkanWindow {
    Arc::new(SimulatedWindow)
}

pub(crate) type AospBackend = VulkanBackend<HeadlessPresentation, crate::AospStreams>;

pub struct VulkanRenderer {
    gpu: Rc<Gpu>,
    backend: Box<dyn CanvasBackend<HostTarget>>,
    paint: SurfacePaint,
    frame: HostTarget,
}

impl VulkanRenderer {
    pub(crate) fn new(registered: &Store) -> Result<Self, TestError> {
        let selected =
            select_backend::<dyn CanvasBackend<HostTarget>>(registered, &Store::default())
                .map_err(TestError::SelectDrawBackend)?;
        let extent =
            PixelExtent::new(SIDE_LENGTH, SIDE_LENGTH).map_err(TestError::SurfaceExtent)?;
        Ok(Self {
            gpu: GPU.with_borrow(Rc::clone),
            backend: selected.value,
            paint: SurfacePaint::new(DamageMode::Whole, None),
            frame: HostTarget::new(extent, OutputColorSpace::SrgbRgba8),
        })
    }

    #[must_use]
    pub fn supports_presentation_time(&self) -> bool {
        self.gpu.display_timing.get()
    }

    pub fn foreign_importer(&self) -> Result<ForeignImporter, RendererError> {
        (self.gpu.reachable()).map_err(RendererError::ForeignExtensions)?;
        Ok(ForeignImporter::new(&self.gpu))
    }

    pub(crate) fn present(
        &mut self,
        painter: &mut Painter,
        request: FrameRequest<'_>,
        imports: &[BoundImport<ForeignImport>],
    ) -> Result<FrameOutcome, TestError> {
        self.gpu.reachable().map_err(TestError::LostDevice)?;
        if self.gpu.pending.replace(false) {
            return Ok(FrameOutcome::Pending);
        }
        let external = self.frame.external_mut();
        *external = ExternalPixels::default();
        for bound in imports {
            let pixels = ImageHandle::new(bound.import.acquire()).ok_or(TestError::ImageIds)?;
            external.bind(bound.image.clone(), pixels);
        }
        let kept_pixels = || Ok::<_, Infallible>(SurfaceContents::Current);
        let plan = (painter.plan_frame(&mut self.paint, request, kept_pixels))
            .map_err(TestError::PlanFrame)?;
        let drawn = (self.backend).execute_plan(&mut self.frame, plan, ReadbackRequest::None);
        let _simulated_frames_take_no_gpu_time = drawn
            .inspect_err(|_| self.paint.invalidate())
            .map_err(TestError::DrawFrame)?;
        Ok(FrameOutcome::Shown)
    }

    pub(crate) fn pixel(&self, x: u32, y: u32) -> Result<[u8; 4], TestError> {
        (self.frame.output().pixel_rgba8(x, y)).map_err(TestError::ReadPixel)
    }
}
