// SPDX-License-Identifier: GPL-3.0-only
use super::FrameCaches;
use lavashell_draw::{DrawError, ImageHandle, PixelExtent, WorkingImage};
use std::sync::Arc;

#[derive(Debug, thiserror::Error)]
enum CacheTestFailure {
    #[error(transparent)]
    Draw(#[from] DrawError),
    #[error("the process ran out of image ids")]
    NoImageId,
}

#[test]
fn the_halvings_of_an_image_drawn_in_consecutive_frames_are_made_once()
-> Result<(), CacheTestFailure> {
    let image = WorkingImage::transparent(PixelExtent::new(8, 4)?);
    let handle = ImageHandle::new(Arc::new(image)).ok_or(CacheTestFailure::NoImageId)?;
    let mut caches = FrameCaches::default();
    let first = caches.halvings(&handle)?;
    let extents: Vec<_> = (first.iter())
        .map(|level| (level.extent().width(), level.extent().height()))
        .collect();
    assert_eq!(extents, [(4, 2), (2, 1), (1, 1)]);
    assert!(Arc::ptr_eq(&first, &caches.halvings(&handle)?));
    caches.start_frame();
    assert!(Arc::ptr_eq(&first, &caches.halvings(&handle)?));
    Ok(())
}
