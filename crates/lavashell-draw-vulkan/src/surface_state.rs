// SPDX-License-Identifier: GPL-3.0-only
use crate::error::{BackendStep, VulkanDrawError};
use crate::frame_slots::FrameSlots;
use crate::glyph_pages::SurfaceGlyphs;
use crate::instance_space::InstanceSpace;
use crate::pipelines::{BLUR_FORMAT, Pipelines, RenderPasses, WORKING_FORMAT};
use crate::steps::Step;
use crate::uploaded_images::UploadedImages;
use ash::vk;
use lavashell_vulkan::{
    ColorFormat, Device, Framebuffer, Image, ImageDescription, ImageView, Recording, RenderPass,
    ResidentImage,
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
    fade_views: Vec<TargetImage>,
    copy: Option<Arc<ImageView>>,
    scratch: Option<ScratchPair>,
    glyphs: SurfaceGlyphs,
    uploaded: UploadedImages,
}

pub(crate) struct RootImage {
    resident: ResidentImage,
    target: TargetImage,
}

pub(crate) struct SurfaceState {
    pub(crate) root: RootImage,
    pub(crate) images: SurfaceImages,
    pub(crate) slots: FrameSlots,
    pub(crate) space: InstanceSpace,
}

const VIEWS_THAT_ALTERNATE: usize = 2;

const TARGET_USAGE: vk::ImageUsageFlags = vk::ImageUsageFlags::from_raw(
    vk::ImageUsageFlags::COLOR_ATTACHMENT.as_raw()
        | vk::ImageUsageFlags::SAMPLED.as_raw()
        | vk::ImageUsageFlags::TRANSFER_SRC.as_raw()
        | vk::ImageUsageFlags::TRANSFER_DST.as_raw(),
);

pub(crate) fn created<T, E: Into<lavashell_vulkan::Error>>(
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

    fn working(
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

impl RootImage {
    fn new(
        device: &Arc<Device>,
        passes: &RenderPasses,
        extent: vk::Extent2D,
    ) -> Result<Self, VulkanDrawError> {
        let description = ImageDescription {
            format: WORKING_FORMAT.format(),
            extent,
            usage: TARGET_USAGE,
        };
        let resting = vk::ImageLayout::COLOR_ATTACHMENT_OPTIMAL;
        let resident = created(ResidentImage::new(device, &description, resting))?;
        Ok(Self {
            target: TargetImage::of(passes, resident.image())?,
            resident,
        })
    }

    pub(crate) const fn resident(&self) -> &ResidentImage {
        &self.resident
    }

    pub(crate) const fn target(&self) -> &TargetImage {
        &self.target
    }
}

impl SurfaceState {
    pub(crate) fn new(
        device: &Arc<Device>,
        pipelines: &Pipelines,
        extent: vk::Extent2D,
    ) -> Result<Self, VulkanDrawError> {
        Ok(Self {
            root: RootImage::new(device, &pipelines.working, extent)?,
            images: SurfaceImages::new(device, extent)?,
            slots: FrameSlots::default(),
            space: InstanceSpace::new(),
        })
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
        Ok(Self {
            extent,
            offscreen: Vec::new(),
            fade_views: Vec::new(),
            copy: None,
            scratch: None,
            glyphs: SurfaceGlyphs::new(device)?,
            uploaded: UploadedImages::default(),
        })
    }

    pub(crate) fn prepare(
        &mut self,
        device: &Arc<Device>,
        pipelines: &Pipelines,
        offscreen_targets: usize,
        steps: &[Step],
    ) -> Result<(), VulkanDrawError> {
        let working = || TargetImage::working(device, &pipelines.working, self.extent);
        let views = (steps.iter().map(Step::views_through_fades))
            .max()
            .unwrap_or(0)
            .min(VIEWS_THAT_ALTERNATE);
        for (pool, needed) in [
            (&mut self.offscreen, offscreen_targets),
            (&mut self.fade_views, views),
        ] {
            pool.truncate(needed);
            while pool.len() < needed {
                pool.push(working()?);
            }
        }
        let reads_the_destination = steps.iter().any(Step::reads_the_destination);
        self.copy = match (reads_the_destination, self.copy.take()) {
            (true, Some(held)) => Some(held),
            (true, None) => Some(self.destination_copy(device)?),
            (false, _) => None,
        };
        let blurs: Vec<_> = steps.iter().flat_map(Step::blurs).collect();
        let reads = blurs.iter().map(|blur| &blur.read);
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

    fn destination_copy(&self, device: &Arc<Device>) -> Result<Arc<ImageView>, VulkanDrawError> {
        let usage = vk::ImageUsageFlags::SAMPLED | vk::ImageUsageFlags::TRANSFER_DST;
        created(ImageView::new(&create_image(
            device,
            WORKING_FORMAT,
            self.extent,
            usage,
        )?))
    }

    pub(crate) fn discard(&self, recording: &mut Recording) -> Result<(), VulkanDrawError> {
        let record = VulkanDrawError::at(BackendStep::RecordFrame);
        let attachment = vk::ImageLayout::COLOR_ATTACHMENT_OPTIMAL;
        let scratch = (self.scratch.iter()).flat_map(|scratch| scratch.targets.iter());
        let images = (self.offscreen.iter().chain(&self.fade_views))
            .map(TargetImage::image)
            .chain(scratch.map(|target| target.view().image()));
        for image in images {
            recording.discard(image, attachment).map_err(&record)?;
        }
        if let Some(copy) = &self.copy {
            (recording.discard(copy.image(), vk::ImageLayout::TRANSFER_DST_OPTIMAL))
                .map_err(&record)?;
        }
        Ok(())
    }

    pub(crate) fn offscreen(&self) -> &[TargetImage] {
        &self.offscreen
    }

    pub(crate) fn fade_views(&self) -> &[TargetImage] {
        &self.fade_views
    }

    pub(crate) fn copy(&self) -> Result<&Arc<ImageView>, VulkanDrawError> {
        self.copy.as_ref().ok_or(VulkanDrawError::ReadWithoutCopy)
    }

    pub(crate) const fn scratch(&self) -> Option<&ScratchPair> {
        self.scratch.as_ref()
    }

    pub(crate) const fn glyphs(&self) -> &SurfaceGlyphs {
        &self.glyphs
    }

    pub(crate) const fn glyphs_mut(&mut self) -> &mut SurfaceGlyphs {
        &mut self.glyphs
    }

    pub(crate) const fn uploaded(&self) -> &UploadedImages {
        &self.uploaded
    }

    pub(crate) const fn uploaded_mut(&mut self) -> &mut UploadedImages {
        &mut self.uploaded
    }
}
