// SPDX-License-Identifier: GPL-3.0-only
use crate::SceneFrame;
use lavashell_draw::{
    AffineTransform, DrawError, ImageBrush, ImageFilter, ImageSource, LeafDraft, PixelExtent,
    PixelRect,
};

pub(super) fn record(
    scene: &SceneFrame,
    extent: PixelExtent,
    dp_to_output: AffineTransform,
    leaf: &mut LeafDraft,
) -> Result<(), DrawError> {
    let pixels = PixelRect::from_extent(extent);
    leaf.draw_image(ImageBrush {
        image: ImageSource::External {
            image: scene.image.clone(),
            crop: extent.pixel_range(),
            color: scene.color,
            filter: ImageFilter::Linear,
        },
        source: pixels,
        destination: dp_to_output.inverse()?.transform_rect_bounds(pixels)?,
    });
    Ok(())
}
