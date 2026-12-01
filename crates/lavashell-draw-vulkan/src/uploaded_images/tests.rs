// SPDX-License-Identifier: GPL-3.0-only
use super::{ImageKey, ImageLevels, ImageUse, LevelPlace, UploadedImages};
use crate::VulkanDrawBackend;
use crate::pipelines::WORKING_FORMAT;
use crate::staged_uploads::StagedBytes;
use crate::test_device::{
    DeviceTestFailure, copy_offset_alignment, create_render_target, open_test_device,
};
use ash::vk;
use lavashell_draw::{
    CanvasBackend, DrawError, FramePlanner, FrameSession, FramesInFlight, ImageBrush, ImageHandle,
    ImageSampling, ImageSource, PixelExtent, PixelRect, ProgramLayer, ReadbackRequest,
    WorkingImage, WorkingPixel,
};
use lavashell_vulkan::{Device, PipelineCache, RenderTarget};
use std::sync::Arc;

const SIDE: u32 = 32;
const IMAGE_WIDTH: u32 = 6;
const IMAGE_HEIGHT: u32 = 5;

fn place(left: u32, top: u32, width: u32, height: u32) -> Result<LevelPlace, DrawError> {
    Ok(LevelPlace {
        left,
        top,
        extent: PixelExtent::new(width, height)?,
    })
}

#[test]
fn a_mip_chain_places_each_halved_level_beside_the_last_below_the_base() -> Result<(), DrawError> {
    let base = PixelExtent::new(5, 3)?;
    assert_eq!(ImageLevels::Base.places(base)?, [place(0, 0, 5, 3)?]);
    assert_eq!(
        ImageLevels::MipChain.places(base)?,
        [place(0, 0, 5, 3)?, place(0, 3, 2, 1)?, place(2, 3, 1, 1)?]
    );
    Ok(())
}

fn checkered_image() -> Result<ImageHandle, DeviceTestFailure> {
    let pixels = (0..IMAGE_WIDTH * IMAGE_HEIGHT)
        .map(|at| WorkingPixel::new([f64::from(at % 2), 0.5, 0.25, 1.0]))
        .collect::<Result<Vec<_>, _>>()?;
    let extent = PixelExtent::new(IMAGE_WIDTH, IMAGE_HEIGHT)?;
    let image = WorkingImage::from_pixels(extent, pixels)?;
    ImageHandle::new(Arc::new(image)).ok_or(DeviceTestFailure::ImageIdsUsedUp)
}

struct Surface {
    device: Arc<Device>,
    backend: VulkanDrawBackend,
    target: RenderTarget,
}

impl Surface {
    fn new() -> Result<Self, DeviceTestFailure> {
        let device = open_test_device()?;
        Ok(Self {
            backend: VulkanDrawBackend::new(
                &PipelineCache::new(&device, None)?,
                &ProgramLayer::default(),
            )?,
            target: create_render_target(
                &device,
                vk::Extent2D {
                    width: SIDE,
                    height: SIDE,
                },
            )?,
            device,
        })
    }

    fn draw(&mut self, image: Option<&ImageHandle>) -> Result<usize, DeviceTestFailure> {
        let mut session = FrameSession::default();
        let mut draft = session.begin(PixelExtent::new(SIDE, SIDE)?);
        let brush = image
            .map(|image| {
                Ok::<_, DrawError>(ImageBrush {
                    image: ImageSource::Decoded {
                        image: image.clone(),
                        sampling: ImageSampling::Linear,
                    },
                    source: PixelRect::from_extent(image.pixels().extent()),
                    destination: PixelRect::from_edges(2.0, 3.0, 26.0, 23.0)?,
                })
            })
            .transpose()?;
        draft.draw(|leaf| brush.into_iter().for_each(|brush| leaf.draw_image(brush)));
        let plan = FramePlanner::default().plan(draft.finish_borrowed())?;
        let completed =
            (self.backend).execute_plan(&mut self.target, &plan, ReadbackRequest::None)?;
        Ok(completed.metrics.uploaded_bytes)
    }

    fn held_images(&self) -> usize {
        (self.backend.renders.get(&self.target.key()))
            .map_or(0, |surface| surface.state.images.uploaded().images.len())
    }
}

#[test]
fn an_image_uploads_once_over_many_frames() -> Result<(), DeviceTestFailure> {
    let mut surface = Surface::new()?;
    let image = checkered_image()?;
    let first = surface.draw(Some(&image))?;
    let again = surface.draw(Some(&image))?;
    for _frame in 0..3 {
        assert_eq!(surface.draw(Some(&image))?, again);
    }
    let texel_bytes =
        image.pixels().extent().pixel_count() * usize::try_from(WORKING_FORMAT.texel_bytes())?;
    let alignment = copy_offset_alignment(&surface.device, WORKING_FORMAT)?;
    let padding_before_the_image = (first - again) - texel_bytes;
    assert!(
        padding_before_the_image < alignment,
        "the image starts at the first multiple of {alignment} bytes after the words of the frame, \
         but {padding_before_the_image} bytes of padding precede it"
    );
    assert_eq!(surface.held_images(), 1);
    Ok(())
}

#[test]
fn an_image_goes_once_every_frame_that_drew_it_finished_and_the_next_frame_draws_without_it()
-> Result<(), DeviceTestFailure> {
    let mut surface = Surface::new()?;
    let image = checkered_image()?;
    let _uploaded: usize = surface.draw(Some(&image))?;
    assert_eq!(surface.held_images(), 1);
    surface.device.wait_idle()?;
    let _nothing_to_upload: usize = surface.draw(None)?;
    assert_eq!(surface.held_images(), 0);
    Ok(())
}

#[test]
fn a_failed_frame_drops_no_image_a_submitted_frame_left_held() -> Result<(), DeviceTestFailure> {
    let device = open_test_device()?;
    let image = checkered_image()?;
    let used = ImageUse {
        key: ImageKey {
            id: image.id(),
            levels: ImageLevels::Base,
        },
        handle: image,
    };
    let mut images = UploadedImages::default();
    let mut staged = StagedBytes::new(device.buffer_offset_alignment());
    let _copies = images.prepare(
        &device,
        std::slice::from_ref(&used),
        &mut staged,
        FramesInFlight::new(1, 1)?,
    )?;
    images.commit_frame();
    let _nothing_to_copy = images.prepare(&device, &[], &mut staged, FramesInFlight::new(5, 5)?)?;
    assert_eq!(images.images.len(), 1);
    let copies_after_the_failed_frame = images.prepare(
        &device,
        std::slice::from_ref(&used),
        &mut staged,
        FramesInFlight::new(6, 6)?,
    )?;
    assert!(copies_after_the_failed_frame.is_empty());
    images.commit_frame();
    assert_eq!(images.images.len(), 1);
    Ok(())
}

#[test]
fn an_image_stays_held_while_the_frame_that_drew_it_is_unfinished_and_goes_once_it_finished()
-> Result<(), DeviceTestFailure> {
    let device = open_test_device()?;
    let image = checkered_image()?;
    let used = ImageUse {
        key: ImageKey {
            id: image.id(),
            levels: ImageLevels::Base,
        },
        handle: image,
    };
    let mut images = UploadedImages::default();
    let mut staged = StagedBytes::new(device.buffer_offset_alignment());
    let _copies = images.prepare(
        &device,
        std::slice::from_ref(&used),
        &mut staged,
        FramesInFlight::new(1, 1)?,
    )?;
    images.commit_frame();
    let _nothing_to_copy = images.prepare(&device, &[], &mut staged, FramesInFlight::new(2, 1)?)?;
    images.commit_frame();
    assert_eq!(images.images.len(), 1);
    let _nothing_to_copy = images.prepare(&device, &[], &mut staged, FramesInFlight::new(3, 3)?)?;
    images.commit_frame();
    assert_eq!(images.images.len(), 0);
    Ok(())
}
