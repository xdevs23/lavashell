// SPDX-License-Identifier: GPL-3.0-only
use super::{FrameImages, ImageKey, ImageLevels, ImageUse, LevelPlace, UploadedImages};
use crate::held_images::HeldImages;
use lavashell_draw::{
    DrawError, FramesInFlight, ImageHandle, PixelExtent, ScalarError, WorkingImage, WorkingPixel,
};
use std::convert::Infallible;
use std::sync::Arc;

const IMAGE_WIDTH: u32 = 6;
const IMAGE_HEIGHT: u32 = 5;

#[derive(Debug, thiserror::Error)]
enum ImageTestFailure {
    #[error(transparent)]
    Draw(#[from] DrawError),
    #[error(transparent)]
    Scalar(#[from] ScalarError),
    #[error("every image id is used")]
    ImageIdsUsedUp,
}

struct StandInImage;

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

fn checkered_use() -> Result<ImageUse, ImageTestFailure> {
    let pixels = (0..IMAGE_WIDTH * IMAGE_HEIGHT)
        .map(|at| WorkingPixel::new([f64::from(at % 2), 0.5, 0.25, 1.0]))
        .collect::<Result<Vec<_>, _>>()?;
    let extent = PixelExtent::new(IMAGE_WIDTH, IMAGE_HEIGHT)?;
    let image = WorkingImage::from_pixels(extent, pixels)?;
    let handle = ImageHandle::new(Arc::new(image)).ok_or(ImageTestFailure::ImageIdsUsedUp)?;
    Ok(ImageUse {
        key: ImageKey {
            id: handle.id(),
            levels: ImageLevels::Base,
        },
        handle,
    })
}

#[derive(Default)]
struct Cache {
    images: UploadedImages<StandInImage>,
    held: HeldImages<StandInImage>,
}

impl Cache {
    fn prepare(&mut self, uses: &[ImageUse]) -> (FrameImages<StandInImage, ()>, usize) {
        let mut uploads = 0;
        let frame = self.images.prepare(&self.held, uses, |_| {
            uploads += 1;
            Ok::<_, Infallible>((StandInImage, None))
        });
        match frame {
            Ok(frame) => (frame, uploads),
            Err(never) => match never {},
        }
    }

    fn submit(&mut self, uses: &[ImageUse], progress: FramesInFlight) -> usize {
        let (frame, uploads) = self.prepare(uses);
        self.images.publish(&frame);
        self.held.commit_frame(frame.images(), progress);
        uploads
    }

    fn fail(&mut self, uses: &[ImageUse]) -> usize {
        self.prepare(uses).1
    }
}

#[test]
fn a_failed_frame_drops_no_image_a_submitted_frame_left_held() -> Result<(), ImageTestFailure> {
    let mut cache = Cache::default();
    let used = checkered_use()?;
    let used = std::slice::from_ref(&used);
    assert_eq!(cache.submit(used, FramesInFlight::new(1, 1)?), 1);
    assert_eq!(cache.fail(&[]), 0);
    assert!(cache.held.image(used[0].key).is_some());
    assert_eq!(cache.submit(used, FramesInFlight::new(6, 6)?), 0);
    assert!(cache.held.image(used[0].key).is_some());
    Ok(())
}

#[test]
fn an_image_staged_by_a_frame_that_failed_is_staged_again_by_the_next_frame()
-> Result<(), ImageTestFailure> {
    let mut cache = Cache::default();
    let used = checkered_use()?;
    let used = std::slice::from_ref(&used);
    assert_eq!(cache.fail(used), 1);
    assert!(cache.images.shared.is_empty());
    assert_eq!(cache.submit(used, FramesInFlight::new(1, 1)?), 1);
    assert_eq!(cache.images.shared.len(), 1);
    Ok(())
}

#[test]
fn an_image_stays_held_while_the_frame_that_drew_it_is_unfinished_and_goes_once_it_finished()
-> Result<(), ImageTestFailure> {
    let mut cache = Cache::default();
    let used = checkered_use()?;
    let key = used.key;
    assert_eq!(cache.submit(&[used], FramesInFlight::new(1, 1)?), 1);
    assert_eq!(cache.submit(&[], FramesInFlight::new(2, 1)?), 0);
    assert!(cache.held.image(key).is_some());
    assert_eq!(cache.submit(&[], FramesInFlight::new(3, 3)?), 0);
    assert!(cache.held.image(key).is_none());
    assert_eq!(cache.submit(&[], FramesInFlight::new(4, 4)?), 0);
    assert!(cache.images.shared.is_empty());
    Ok(())
}

#[test]
fn a_frame_uploads_an_image_used_twice_once() -> Result<(), ImageTestFailure> {
    let mut cache = Cache::default();
    let used = checkered_use()?;
    let (frame, uploads) = cache.prepare(&[used.clone(), used.clone()]);
    assert_eq!(uploads, 1);
    assert_eq!(frame.images().count(), 1);
    assert!(frame.image(used.key).is_ok());
    Ok(())
}
