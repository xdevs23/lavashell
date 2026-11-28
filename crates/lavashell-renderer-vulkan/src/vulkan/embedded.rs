// SPDX-License-Identifier: GPL-3.0-only

use super::painter_recipe::PainterRecipe;
use super::skia_handoff::{
    SkiaContext, SkiaDevice, SkiaFormat, SkiaImage, YcbcrConversion, backend_semaphore,
    context_state, direct_context, image_info, skia_layout,
};
use super::{cache_budget, mask_coverage};
use crate::Error;
use ash::vk;
use lavashell_core::prelude::PixelSize;
use lavashell_vulkan::{
    Device, HostImage, ImageDescription, ImageState, QueueFamily, Semaphore, Submission,
};
use skia_safe::gpu::{self, SurfaceOrigin, vk as skvk};
use skia_safe::{Canvas, Surface};
use std::sync::Arc;

const DRAWN_USAGE: vk::ImageUsageFlags = vk::ImageUsageFlags::from_raw(
    vk::ImageUsageFlags::COLOR_ATTACHMENT.as_raw()
        | vk::ImageUsageFlags::TRANSFER_SRC.as_raw()
        | vk::ImageUsageFlags::TRANSFER_DST.as_raw(),
);

struct CheckedImage {
    format: SkiaFormat,
    size: (i32, i32),
}

fn checked(image: vk::Image, description: ImageDescription) -> Result<CheckedImage, Error> {
    if image == vk::Image::null() {
        return Err(Error::EmbeddedImageHandle);
    }
    if !description.usage.contains(DRAWN_USAGE) {
        return Err(Error::EmbeddedImageUsage(description.usage));
    }
    let format =
        SkiaFormat::of(description.format).ok_or(Error::EmbeddedFormat(description.format))?;
    let pixels = pixel_size(description);
    let size = (pixels.signed())
        .filter(|&(width, height)| width > 0 && height > 0)
        .ok_or(Error::EmbeddedImageSize(pixels))?;
    Ok(CheckedImage { format, size })
}

fn pixel_size(description: ImageDescription) -> PixelSize {
    PixelSize::new(description.extent.width, description.extent.height)
}

pub struct EmbeddedVulkanRenderer {
    context: SkiaContext,
    consumed: Option<Submission>,
    ready: Arc<Semaphore>,
    painter_recipe: PainterRecipe,
    pub device_name: String,
}

impl EmbeddedVulkanRenderer {
    /// # Safety
    /// No call of this renderer, including its creation and its drop, may overlap with a use of the queue of `device`
    /// that bypasses `device`, because Skia submits to that queue directly. No other thread may submit to the queue at
    /// the same time, and the queue must support graphics.
    pub unsafe fn new(device: &Arc<Device>) -> Result<Self, Error> {
        let api_version = device.instance().api_version();
        if api_version < vk::API_VERSION_1_1 {
            return Err(Error::HostApiVersion(api_version));
        }
        let physical = device.physical_device();
        let device_name = physical.name().map_err(Error::PhysicalDevice)?;
        let cache_bytes = cache_budget::initial_limit(&physical)?;
        let handles = SkiaDevice::of(device, YcbcrConversion::Off)?;
        let (context, glyphs) = mask_coverage::checked_context(|glyphs| {
            // SAFETY: skia-safe has no safe constructor, because Skia stores raw handles that no Rust lifetime can
            // bind. The objects of the device outlive the context, because `SkiaContext` drops the context before its
            // `Arc` of the device. By the contract of this function, the host does not use the queue while the
            // renderer uses it.
            unsafe { direct_context(&handles, glyphs, cache_bytes) }
                .map(|context| SkiaContext::of_host(context, device.clone()))
        })?;
        let ready = Semaphore::new(device).map_err(Error::ReadySemaphore)?;
        let painter_recipe = PainterRecipe::new(&physical, glyphs);
        Ok(Self {
            context,
            consumed: None,
            ready,
            painter_recipe,
            device_name,
        })
    }

    pub fn painter(
        &self,
        fonts: &lavashell_renderer::Fonts,
    ) -> Result<lavashell_renderer::Painter, crate::Error> {
        self.painter_recipe.painter(fonts)
    }

    #[must_use]
    pub fn ready_semaphore(&self) -> Arc<Semaphore> {
        self.ready.clone()
    }

    pub fn check(image: vk::Image, description: ImageDescription) -> Result<(), Error> {
        checked(image, description).map(drop)
    }

    pub fn draw<T>(
        &mut self,
        target: HostImage,
        draw: impl FnOnce(&Canvas) -> T,
    ) -> Result<T, Error> {
        let (mut surface, backend, state) = match self.waiting_surface(&target) {
            Ok(prepared) => prepared,
            Err(failure) => {
                return Err(match self.consume_ready(target.into_ready()) {
                    Ok(()) => failure,
                    Err(stuck) => Error::Several(vec![failure, stuck]),
                });
            }
        };
        let drawn = draw(surface.canvas());
        let context = &mut *self.context;
        context.flush_surface(&mut surface);
        let handed_back = context.set_backend_render_target_state(&backend, &state);
        let submitted = context.submit(None);
        if !handed_back {
            return Err(Error::EmbeddedReturnLayout(target.exit().layout));
        }
        if !submitted {
            return Err(Error::EmbeddedSubmit);
        }
        Ok(drawn)
    }

    fn waiting_surface(
        &mut self,
        target: &HostImage,
    ) -> Result<(Surface, gpu::BackendRenderTarget, gpu::MutableTextureState), Error> {
        cache_budget::refresh(&mut self.context)?;
        let device = self.context.device();
        let current = target
            .ready()
            .is_none_or(|ready| Arc::ptr_eq(ready, &self.ready));
        if !Arc::ptr_eq(target.device(), device) || !current {
            return Err(Error::ForeignHostObject);
        }
        let exit = target.exit();
        let state = skvk::mutable_texture_states::new_vulkan(
            skia_layout(exit.layout).ok_or(Error::EmbeddedLayout(exit.layout))?,
            self.family_index(exit),
        );
        let description = target.description();
        let CheckedImage { format, size } = checked(target.handle(), description)?;
        let entry = target.entry();
        let image = SkiaImage {
            image: target.handle(),
            layout: skia_layout(entry.layout).ok_or(Error::EmbeddedLayout(entry.layout))?,
            format: format.skia(),
            usage: description.usage,
            queue_family: self.family_index(entry),
            conversion: None,
        };
        // SAFETY: By the contract of `HostImage::new`, the image exists until the submissions that use it finish. Skia
        // receives the host image without a lifetime.
        let info = unsafe { image_info(&image) }?;
        let backend = gpu::backend_render_targets::make_vk(size, &info);
        let context = &mut *self.context;
        let mut surface = gpu::surfaces::wrap_backend_render_target(
            context,
            &backend,
            SurfaceOrigin::TopLeft,
            format.color_type(),
            Some(format.color_space()),
            None,
        )
        .ok_or_else(|| Error::WrapHostImage {
            format: description.format,
            usage: description.usage,
            size: pixel_size(description),
            context: context_state(context),
        })?;
        if target.ready().is_some() {
            // SAFETY: The renderer holds the semaphore, as the check above confirmed. Dropping the renderer waits for
            // the queue before the semaphore is destroyed, so the semaphore outlives the submissions of the draw.
            // skia-safe accepts a semaphore only as a handle without a lifetime.
            let semaphore = unsafe { backend_semaphore(self.ready.handle()) }?;
            if !surface.wait(&[semaphore], false) {
                return Err(Error::WaitSemaphore);
            }
        }
        Ok((surface, backend, state))
    }

    fn family_index(&self, state: ImageState) -> u32 {
        match state.family {
            QueueFamily::Device => self.context.device().queue_family(),
            QueueFamily::External => vk::QUEUE_FAMILY_EXTERNAL,
        }
    }

    fn consume_ready(&mut self, ready: Option<Arc<Semaphore>>) -> Result<(), Error> {
        let Some(ready) = ready else {
            return Ok(());
        };
        let device = self.context.device();
        let consumed = device.signal().map_err(Error::ConsumeReadySignal)?;
        let current = Arc::ptr_eq(&ready, &self.ready);
        self.consumed = Some(consumed.holding(ready));
        if current {
            self.ready = Semaphore::new(device).map_err(Error::ReadySemaphore)?;
        }
        Ok(())
    }
}

impl Drop for EmbeddedVulkanRenderer {
    fn drop(&mut self) {
        if let Err(error) = (self.context.device())
            .signal()
            .and_then(|submission| submission.wait())
        {
            log::error!(
                "the embedded renderer cannot wait for its work on the host queue: {error}"
            );
        }
    }
}
