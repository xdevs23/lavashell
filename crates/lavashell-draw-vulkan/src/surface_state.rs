// SPDX-License-Identifier: GPL-3.0-only
use crate::error::{BackendStep, VulkanDrawError};
use crate::frame_slots::FrameSlots;
use crate::glyph_pages::SurfaceGlyphs;
use crate::instance_buffer::{DeviceInstanceSpace, device_instance_space};
use crate::pipelines::{BLUR_FORMAT, Pipelines, RenderPasses, WORKING_FORMAT};
use crate::sampled_state::SAMPLED;
use crate::steps::Step;
use crate::uploaded_images::UploadedImage;
use ash::vk;
use lavashell_draw_gpu::{HeldImages, PathTileCache};
use lavashell_vulkan::{
    ColorFormat, Device, Framebuffer, Image, ImageDescription, ImageView, Recording, RenderPass,
    ResidentImage,
};
use std::sync::Arc;

pub(crate) struct TargetImage {
    loading: Arc<Framebuffer>,
    clearing: Arc<Framebuffer>,
}

pub(crate) struct ScratchTarget {
    resident: ResidentImage,
    framebuffer: Arc<Framebuffer>,
}

pub(crate) struct ScratchPair {
    extent: vk::Extent2D,
    targets: [ScratchTarget; 2],
}

pub(crate) struct SurfaceImages {
    extent: vk::Extent2D,
    offscreen: Vec<ResidentTarget>,
    fade_views: Vec<ResidentTarget>,
    copy: Option<ResidentTarget>,
    scratch: Option<ScratchPair>,
    glyphs: SurfaceGlyphs,
    held: HeldImages<UploadedImage>,
}

pub(crate) struct ResidentTarget {
    resident: ResidentImage,
    target: TargetImage,
}

pub(crate) struct SurfaceState {
    pub(crate) root: ResidentTarget,
    pub(crate) images: SurfaceImages,
    pub(crate) slots: FrameSlots,
    pub(crate) space: DeviceInstanceSpace,
    pub(crate) path_tiles: PathTileCache,
}

const VIEWS_THAT_ALTERNATE: usize = 2;

pub(crate) const TRANSPARENT: vk::ClearColorValue = vk::ClearColorValue { float32: [0.0; 4] };

const TARGET_USAGE: vk::ImageUsageFlags = vk::ImageUsageFlags::from_raw(
    vk::ImageUsageFlags::COLOR_ATTACHMENT.as_raw()
        | vk::ImageUsageFlags::SAMPLED.as_raw()
        | vk::ImageUsageFlags::TRANSFER_DST.as_raw(),
);

pub(crate) fn created<T, E: Into<lavashell_vulkan::Error>>(
    result: Result<T, E>,
) -> Result<T, VulkanDrawError> {
    result.map_err(VulkanDrawError::at(BackendStep::CreateSurfaceImages))
}

fn cleared_resident(
    device: &Arc<Device>,
    format: ColorFormat,
    extent: vk::Extent2D,
    usage: vk::ImageUsageFlags,
    resting: vk::ImageLayout,
) -> Result<ResidentImage, VulkanDrawError> {
    let description = ImageDescription {
        format: format.format(),
        extent,
        usage,
    };
    created(ResidentImage::cleared(
        device,
        &description,
        resting,
        TRANSPARENT,
    ))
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

impl ResidentTarget {
    pub(crate) fn new(
        device: &Arc<Device>,
        passes: &RenderPasses,
        extent: vk::Extent2D,
    ) -> Result<Self, VulkanDrawError> {
        let resting = vk::ImageLayout::COLOR_ATTACHMENT_OPTIMAL;
        Self::resting_in(device, passes, extent, resting)
    }

    fn sampled(
        device: &Arc<Device>,
        passes: &RenderPasses,
        extent: vk::Extent2D,
    ) -> Result<Self, VulkanDrawError> {
        Self::resting_in(device, passes, extent, SAMPLED.layout)
    }

    fn resting_in(
        device: &Arc<Device>,
        passes: &RenderPasses,
        extent: vk::Extent2D,
        resting: vk::ImageLayout,
    ) -> Result<Self, VulkanDrawError> {
        let resident = cleared_resident(device, WORKING_FORMAT, extent, TARGET_USAGE, resting)?;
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
            root: ResidentTarget::new(device, &pipelines.shapes().working, extent)?,
            images: SurfaceImages::new(device, extent)?,
            slots: FrameSlots::default(),
            space: device_instance_space(),
            path_tiles: PathTileCache::default(),
        })
    }
}

impl ScratchTarget {
    fn new(
        device: &Arc<Device>,
        pass: &Arc<RenderPass>,
        extent: vk::Extent2D,
    ) -> Result<Self, VulkanDrawError> {
        let usage = vk::ImageUsageFlags::COLOR_ATTACHMENT
            | vk::ImageUsageFlags::SAMPLED
            | vk::ImageUsageFlags::TRANSFER_DST;
        let resting = vk::ImageLayout::COLOR_ATTACHMENT_OPTIMAL;
        let resident = cleared_resident(device, BLUR_FORMAT, extent, usage, resting)?;
        let view = created(ImageView::new(resident.image()))?;
        Ok(Self {
            framebuffer: framebuffer(pass, &view)?,
            resident,
        })
    }

    pub(crate) const fn framebuffer(&self) -> &Arc<Framebuffer> {
        &self.framebuffer
    }
}

impl ScratchPair {
    pub(crate) const fn targets(&self) -> &[ScratchTarget; 2] {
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
            held: HeldImages::default(),
        })
    }

    pub(crate) fn prepare(
        &mut self,
        device: &Arc<Device>,
        pipelines: &Pipelines,
        offscreen_targets: usize,
        steps: &[Step],
    ) -> Result<(), VulkanDrawError> {
        let working = || ResidentTarget::new(device, &pipelines.shapes().working, self.extent);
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
            (true, None) => Some(ResidentTarget::sampled(
                device,
                &pipelines.shapes().working,
                self.extent,
            )?),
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
        let target = || ScratchTarget::new(device, &pipelines.shapes().blur_pass, extent);
        self.scratch = Some(ScratchPair {
            extent,
            targets: [target()?, target()?],
        });
        Ok(())
    }

    pub(crate) fn track(&self, recording: &mut Recording) -> Result<(), VulkanDrawError> {
        let targets = (self
            .offscreen
            .iter()
            .chain(&self.fade_views)
            .chain(&self.copy))
        .map(ResidentTarget::resident);
        let scratch = (self.scratch.iter())
            .flat_map(|scratch| &scratch.targets)
            .map(|target| &target.resident);
        for resident in targets.chain(scratch) {
            (recording.track_resident(resident))
                .map_err(VulkanDrawError::at(BackendStep::RecordFrame))?;
        }
        Ok(())
    }

    pub(crate) fn offscreen(&self) -> impl Iterator<Item = &TargetImage> {
        self.offscreen.iter().map(ResidentTarget::target)
    }

    pub(crate) fn fade_views(&self) -> impl Clone + Iterator<Item = &TargetImage> {
        self.fade_views.iter().map(ResidentTarget::target)
    }

    pub(crate) fn copy(&self) -> Result<&TargetImage, VulkanDrawError> {
        (self.copy.as_ref())
            .map(ResidentTarget::target)
            .ok_or(VulkanDrawError::ReadWithoutCopy)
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

    pub(crate) const fn held(&self) -> &HeldImages<UploadedImage> {
        &self.held
    }

    pub(crate) const fn held_mut(&mut self) -> &mut HeldImages<UploadedImage> {
        &mut self.held
    }
}
