// SPDX-License-Identifier: GPL-3.0-only
use super::{ImageKey, ImageLevels, ImageUse, LevelPlace, UploadedImage, UploadedImages};
use crate::VulkanDrawBackend;
use crate::held_images::HeldImages;
use crate::pipelines::{Pipelines, WORKING_FORMAT};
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

fn linear_use(image: &ImageHandle) -> ImageUse {
    ImageUse {
        key: ImageKey {
            id: image.id(),
            levels: ImageLevels::Base,
        },
        handle: image.clone(),
    }
}

struct Surfaces {
    device: Arc<Device>,
    backend: VulkanDrawBackend,
    targets: Vec<RenderTarget>,
}

impl Surfaces {
    fn new(count: usize) -> Result<Self, DeviceTestFailure> {
        let device = open_test_device()?;
        let extent = vk::Extent2D {
            width: SIDE,
            height: SIDE,
        };
        Ok(Self {
            backend: VulkanDrawBackend::new(
                &PipelineCache::new(&device, None)?,
                &ProgramLayer::default(),
            )?,
            targets: (0..count)
                .map(|_| create_render_target(&device, extent))
                .collect::<Result<_, _>>()?,
            device,
        })
    }

    fn draw(
        &mut self,
        surface: usize,
        image: Option<(&ImageHandle, ImageSampling)>,
    ) -> Result<usize, DeviceTestFailure> {
        let mut session = FrameSession::default();
        let mut draft = session.begin(PixelExtent::new(SIDE, SIDE)?);
        let brush = image
            .map(|(image, sampling)| {
                Ok::<_, DrawError>(ImageBrush {
                    image: ImageSource::Decoded {
                        image: image.clone(),
                        sampling,
                    },
                    source: PixelRect::from_extent(image.pixels().extent()),
                    destination: PixelRect::from_edges(2.0, 3.0, 26.0, 23.0)?,
                })
            })
            .transpose()?;
        draft.draw(|leaf| brush.into_iter().for_each(|brush| leaf.draw_image(brush)));
        let plan = FramePlanner::default().plan(draft.finish_borrowed())?;
        let target = (self.targets.get_mut(surface)).ok_or(DeviceTestFailure::Missing("target"))?;
        let completed = (self.backend).execute_plan(target, &plan, ReadbackRequest::None)?;
        Ok(completed.metrics.uploaded_bytes)
    }

    fn held(&self, surface: usize, key: ImageKey) -> Option<Arc<UploadedImage>> {
        let target = self.targets.get(surface)?;
        let held = &self.backend.renders.get(target.key())?.state.images;
        held.held().image(key)
    }

    fn retire(&mut self, surface: usize) -> Result<(), DeviceTestFailure> {
        let target = self
            .targets
            .get(surface)
            .ok_or(DeviceTestFailure::Missing("target"))?;
        CanvasBackend::<RenderTarget>::retire(&mut self.backend, target.key());
        Ok(())
    }
}

fn image_bytes(image: &ImageHandle) -> Result<usize, DeviceTestFailure> {
    Ok(image.pixels().extent().pixel_count() * usize::try_from(WORKING_FORMAT.texel_bytes())?)
}

#[test]
fn an_image_uploads_once_over_many_frames() -> Result<(), DeviceTestFailure> {
    let mut surfaces = Surfaces::new(1)?;
    let image = checkered_image()?;
    let drawn = Some((&image, ImageSampling::Linear));
    let first = surfaces.draw(0, drawn)?;
    let again = surfaces.draw(0, drawn)?;
    for _frame in 0..3 {
        assert_eq!(surfaces.draw(0, drawn)?, again);
    }
    let alignment = copy_offset_alignment(&surfaces.device, WORKING_FORMAT)?;
    let padding_before_the_image = (first - again) - image_bytes(&image)?;
    assert!(
        padding_before_the_image < alignment,
        "the image starts at the first multiple of {alignment} bytes after the words of the frame, \
         but {padding_before_the_image} bytes of padding precede it"
    );
    assert!(surfaces.held(0, linear_use(&image).key).is_some());
    Ok(())
}

#[test]
fn a_mip_chain_uploads_only_its_base_level() -> Result<(), DeviceTestFailure> {
    let mut surfaces = Surfaces::new(1)?;
    let image = checkered_image()?;
    let drawn = Some((&image, ImageSampling::Mipmapped));
    let first = surfaces.draw(0, drawn)?;
    let again = surfaces.draw(0, drawn)?;
    let alignment = copy_offset_alignment(&surfaces.device, WORKING_FORMAT)?;
    let staged_for_the_image = first - again;
    let base = image_bytes(&image)?;
    assert!(
        (base..base + alignment).contains(&staged_for_the_image),
        "a mip chain stages its {base} bytes of base texels, but the frame staged {staged_for_the_image} bytes for it"
    );
    Ok(())
}

#[test]
fn an_image_goes_once_every_frame_that_drew_it_finished_and_the_next_frame_draws_without_it()
-> Result<(), DeviceTestFailure> {
    let mut surfaces = Surfaces::new(1)?;
    let image = checkered_image()?;
    let key = linear_use(&image).key;
    let _uploaded: usize = surfaces.draw(0, Some((&image, ImageSampling::Linear)))?;
    let uploaded = (surfaces.held(0, key).as_ref())
        .map(Arc::downgrade)
        .ok_or(DeviceTestFailure::Missing("held image"))?;
    surfaces.device.wait_idle()?;
    let _nothing_to_upload: usize = surfaces.draw(0, None)?;
    assert!(surfaces.held(0, key).is_none());
    assert_eq!(uploaded.strong_count(), 0);
    Ok(())
}

#[test]
fn surfaces_of_one_device_upload_an_image_once_and_sample_the_same_texture()
-> Result<(), DeviceTestFailure> {
    let mut surfaces = Surfaces::new(3)?;
    let image = checkered_image()?;
    for sampling in [ImageSampling::Linear, ImageSampling::Mipmapped] {
        let drawn = Some((&image, sampling));
        let key = ImageKey {
            id: image.id(),
            levels: ImageLevels::of(sampling),
        };
        let uploading = surfaces.draw(0, drawn)?;
        let following = [surfaces.draw(1, drawn)?, surfaces.draw(2, drawn)?];
        let steady = surfaces.draw(0, drawn)?;
        assert!(uploading > steady);
        assert_eq!(following, [steady; 2]);
        let held = (0..3)
            .map(|surface| surfaces.held(surface, key))
            .collect::<Option<Vec<_>>>()
            .ok_or(DeviceTestFailure::Missing("held image"))?;
        assert!(held.iter().all(|image| Arc::ptr_eq(image, &held[0])));
    }
    Ok(())
}

#[test]
fn retiring_the_surface_that_uploaded_an_image_leaves_it_with_the_surfaces_still_drawing_it()
-> Result<(), DeviceTestFailure> {
    let mut surfaces = Surfaces::new(2)?;
    let image = checkered_image()?;
    let drawn = Some((&image, ImageSampling::Mipmapped));
    let key = ImageKey {
        id: image.id(),
        levels: ImageLevels::MipChain,
    };
    let _uploaded: usize = surfaces.draw(0, drawn)?;
    let steady = surfaces.draw(1, drawn)?;
    let uploaded = (surfaces.held(0, key).as_ref())
        .map(Arc::downgrade)
        .ok_or(DeviceTestFailure::Missing("held image"))?;
    surfaces.retire(0)?;
    assert_eq!(surfaces.draw(1, drawn)?, steady);
    let still_held = surfaces.held(1, key);
    assert!(
        (uploaded.upgrade().as_ref())
            .zip(still_held.as_ref())
            .is_some_and(|(uploaded, held)| Arc::ptr_eq(uploaded, held))
    );
    drop(still_held);
    surfaces.device.wait_idle()?;
    let _nothing_to_upload: usize = surfaces.draw(1, None)?;
    assert_eq!(uploaded.strong_count(), 0);
    Ok(())
}

struct Cache {
    device: Arc<Device>,
    pipelines: Pipelines,
    images: UploadedImages,
    held: HeldImages,
    staged: StagedBytes,
}

impl Cache {
    fn new() -> Result<Self, DeviceTestFailure> {
        let device = open_test_device()?;
        Ok(Self {
            pipelines: Pipelines::new(
                &PipelineCache::new(&device, None)?,
                &ProgramLayer::default(),
            )?,
            images: UploadedImages::default(),
            held: HeldImages::default(),
            staged: StagedBytes::new(device.buffer_offset_alignment()),
            device,
        })
    }

    fn frame(
        &mut self,
        uses: &[ImageUse],
        progress: Option<FramesInFlight>,
    ) -> Result<usize, DeviceTestFailure> {
        let (frame, copies) = self.images.prepare(
            &self.device,
            &self.pipelines,
            &self.held,
            uses,
            &mut self.staged,
        )?;
        if let Some(progress) = progress {
            self.images.publish(&frame);
            self.held.commit_frame(&frame, progress);
        }
        Ok(copies.len())
    }
}

#[test]
fn a_failed_frame_drops_no_image_a_submitted_frame_left_held() -> Result<(), DeviceTestFailure> {
    let mut cache = Cache::new()?;
    let used = linear_use(&checkered_image()?);
    let used = std::slice::from_ref(&used);
    assert_eq!(cache.frame(used, Some(FramesInFlight::new(1, 1)?))?, 1);
    let _failed_frame_copies_nothing: usize = cache.frame(&[], None)?;
    assert!(cache.held.image(used[0].key).is_some());
    assert_eq!(cache.frame(used, Some(FramesInFlight::new(6, 6)?))?, 0);
    assert!(cache.held.image(used[0].key).is_some());
    Ok(())
}

#[test]
fn an_image_staged_by_a_frame_that_failed_is_staged_again_by_the_next_frame()
-> Result<(), DeviceTestFailure> {
    let mut cache = Cache::new()?;
    let used = linear_use(&checkered_image()?);
    let used = std::slice::from_ref(&used);
    assert_eq!(cache.frame(used, None)?, 1);
    assert!(cache.images.shared.is_empty());
    assert_eq!(cache.frame(used, Some(FramesInFlight::new(1, 1)?))?, 1);
    assert_eq!(cache.images.shared.len(), 1);
    Ok(())
}

#[test]
fn an_image_stays_held_while_the_frame_that_drew_it_is_unfinished_and_goes_once_it_finished()
-> Result<(), DeviceTestFailure> {
    let mut cache = Cache::new()?;
    let used = linear_use(&checkered_image()?);
    let key = used.key;
    let _copies: usize = cache.frame(&[used], Some(FramesInFlight::new(1, 1)?))?;
    let _nothing_to_copy: usize = cache.frame(&[], Some(FramesInFlight::new(2, 1)?))?;
    assert!(cache.held.image(key).is_some());
    let _nothing_to_copy: usize = cache.frame(&[], Some(FramesInFlight::new(3, 3)?))?;
    assert!(cache.held.image(key).is_none());
    let _nothing_to_copy: usize = cache.frame(&[], Some(FramesInFlight::new(4, 4)?))?;
    assert!(cache.images.shared.is_empty());
    Ok(())
}
