// SPDX-License-Identifier: GPL-3.0-only
use crate::error::{BackendStep, VulkanDrawError};
use crate::frame_slots::FrameSlots;
use crate::pipelines::{BLUR_FORMAT, Pipelines, RenderPasses, WORKING_FORMAT};
use crate::steps::Step;
use ash::vk;
use lavashell_draw::WorkingImage;
use lavashell_vulkan::{
    ColorFormat, Device, Framebuffer, Image, ImageDescription, ImageView, Recording, RenderPass,
    RenderTarget,
};
use std::sync::Arc;

pub(crate) struct TargetImage {
    loading: Arc<Framebuffer>,
    clearing: Arc<Framebuffer>,
}

pub(crate) struct ScratchPair {
    extent: vk::Extent2D,
    targets: [Arc<Framebuffer>; 2],
}

pub(crate) struct SurfaceImages {
    extent: vk::Extent2D,
    offscreen: Vec<TargetImage>,
    copy: Arc<ImageView>,
    scratch: Option<ScratchPair>,
}

pub(crate) struct HostRoot {
    pub(crate) target: RenderTarget,
    pub(crate) decoded: WorkingImage,
}

pub(crate) struct SurfaceState {
    pub(crate) root: TargetImage,
    pub(crate) images: SurfaceImages,
    pub(crate) slots: FrameSlots,
    pub(crate) host: Option<HostRoot>,
}

const TARGET_USAGE: vk::ImageUsageFlags = vk::ImageUsageFlags::from_raw(
    vk::ImageUsageFlags::COLOR_ATTACHMENT.as_raw()
        | vk::ImageUsageFlags::SAMPLED.as_raw()
        | vk::ImageUsageFlags::TRANSFER_SRC.as_raw()
        | vk::ImageUsageFlags::TRANSFER_DST.as_raw(),
);

fn created<T, E: Into<lavashell_vulkan::Error>>(
    result: Result<T, E>,
) -> Result<T, VulkanDrawError> {
    result.map_err(VulkanDrawError::at(BackendStep::CreateSurfaceImages))
}

pub(crate) fn create_image(
    device: &Arc<Device>,
    format: ColorFormat,
    extent: vk::Extent2D,
    usage: vk::ImageUsageFlags,
) -> Result<Arc<Image>, VulkanDrawError> {
    let description = ImageDescription {
        format: format.format(),
        extent,
        usage,
    };
    created(Image::new(device, &description))
}

fn framebuffer(
    pass: &Arc<RenderPass>,
    view: &Arc<ImageView>,
) -> Result<Arc<Framebuffer>, VulkanDrawError> {
    created(Framebuffer::new(pass, view))
}

impl TargetImage {
    pub(crate) fn of(passes: &RenderPasses, image: &Arc<Image>) -> Result<Self, VulkanDrawError> {
        let view = created(ImageView::new(image))?;
        Ok(Self {
            loading: framebuffer(&passes.loading, &view)?,
            clearing: framebuffer(&passes.clearing, &view)?,
        })
    }

    pub(crate) fn working(
        device: &Arc<Device>,
        passes: &RenderPasses,
        extent: vk::Extent2D,
    ) -> Result<Self, VulkanDrawError> {
        Self::of(
            passes,
            &create_image(device, WORKING_FORMAT, extent, TARGET_USAGE)?,
        )
    }

    pub(crate) fn image(&self) -> &Arc<Image> {
        self.loading.view().image()
    }

    pub(crate) fn view(&self) -> &Arc<ImageView> {
        self.loading.view()
    }

    pub(crate) const fn loading(&self) -> &Arc<Framebuffer> {
        &self.loading
    }

    pub(crate) const fn clearing(&self) -> &Arc<Framebuffer> {
        &self.clearing
    }
}

impl ScratchPair {
    pub(crate) const fn targets(&self) -> &[Arc<Framebuffer>; 2] {
        &self.targets
    }
}

fn grown_scratch_side(needed: u32, surface: u32) -> u32 {
    needed
        .checked_next_power_of_two()
        .map_or(surface, |side| side.min(surface))
}

impl SurfaceImages {
    pub(crate) fn new(device: &Arc<Device>, extent: vk::Extent2D) -> Result<Self, VulkanDrawError> {
        let usage = vk::ImageUsageFlags::SAMPLED | vk::ImageUsageFlags::TRANSFER_DST;
        let image = create_image(device, WORKING_FORMAT, extent, usage)?;
        Ok(Self {
            extent,
            offscreen: Vec::new(),
            copy: created(ImageView::new(&image))?,
            scratch: None,
        })
    }

    pub(crate) fn prepare(
        &mut self,
        device: &Arc<Device>,
        pipelines: &Pipelines,
        offscreen_targets: usize,
        steps: &[Step],
    ) -> Result<(), VulkanDrawError> {
        while self.offscreen.len() < offscreen_targets {
            let target = TargetImage::working(device, &pipelines.working, self.extent)?;
            self.offscreen.push(target);
        }
        let reads = steps.iter().filter_map(|step| match step {
            Step::Backdrop { blur, .. } => Some(&blur.read),
            Step::Composite { blur, .. } => blur.as_ref().map(|blur| &blur.read),
            Step::Geometry { .. } => None,
        });
        let held = self.scratch.as_ref().map(|scratch| scratch.extent);
        let side = |range: &std::ops::Range<u32>| range.end.saturating_sub(range.start);
        let Some(needed) = reads
            .map(|read| [side(&read.columns), side(&read.rows)])
            .reduce(|[most_width, most_height], [width, height]| {
                [most_width.max(width), most_height.max(height)]
            })
        else {
            return Ok(());
        };
        let held_sides = held.map_or([0, 0], |held| [held.width, held.height]);
        if needed
            .iter()
            .zip(held_sides)
            .all(|(needed, held)| *needed <= held)
        {
            return Ok(());
        }
        let extent = vk::Extent2D {
            width: grown_scratch_side(needed[0].max(held_sides[0]), self.extent.width),
            height: grown_scratch_side(needed[1].max(held_sides[1]), self.extent.height),
        };
        let usage = vk::ImageUsageFlags::COLOR_ATTACHMENT | vk::ImageUsageFlags::SAMPLED;
        let target = || {
            let image = create_image(device, BLUR_FORMAT, extent, usage)?;
            framebuffer(&pipelines.blur_pass, &created(ImageView::new(&image))?)
        };
        self.scratch = Some(ScratchPair {
            extent,
            targets: [target()?, target()?],
        });
        Ok(())
    }

    pub(crate) fn discard(&self, recording: &mut Recording) -> Result<(), VulkanDrawError> {
        let record = VulkanDrawError::at(BackendStep::RecordFrame);
        let attachment = vk::ImageLayout::COLOR_ATTACHMENT_OPTIMAL;
        let scratch = (self.scratch.iter()).flat_map(|scratch| scratch.targets.iter());
        let images = (self.offscreen.iter().map(TargetImage::image))
            .chain(scratch.map(|target| target.view().image()));
        for image in images {
            recording.discard(image, attachment).map_err(&record)?;
        }
        recording
            .discard(self.copy.image(), vk::ImageLayout::TRANSFER_DST_OPTIMAL)
            .map_err(record)
    }

    pub(crate) fn offscreen(&self) -> &[TargetImage] {
        &self.offscreen
    }

    pub(crate) const fn copy(&self) -> &Arc<ImageView> {
        &self.copy
    }

    pub(crate) const fn scratch(&self) -> Option<&ScratchPair> {
        self.scratch.as_ref()
    }
}
