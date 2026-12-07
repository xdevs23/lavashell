// SPDX-License-Identifier: GPL-3.0-only
use super::BridgeError;
use super::framing::visible_part;
use crate::paint::StreamFrames;
use lavashell_core::scene::tree::StreamLeaf;
use lavashell_draw::{
    DrawError, ImageBrush, ImageFilter, ImageSource, LeafDraft, PixelRange, PixelRect,
};

pub(super) fn record(
    streams: &StreamFrames,
    stream: &StreamLeaf,
    leaf: &mut LeafDraft,
) -> Result<(), BridgeError> {
    let image = stream.image();
    let size = (image.size.width, image.size.height);
    let Some(visible) = visible_part(stream.destination(), stream.frame(), size)? else {
        return Ok(());
    };
    let bound = streams.image_of(image)?;
    leaf.draw_image(ImageBrush {
        image: ImageSource::External {
            image: bound.image.clone(),
            crop: bound.crop.clone(),
            color: bound.color,
            filter: ImageFilter::Linear,
        },
        source: inside_crop(visible.source, &bound.crop)?,
        destination: visible.destination,
    });
    Ok(())
}

fn inside_crop(source: PixelRect, crop: &PixelRange) -> Result<PixelRect, DrawError> {
    let [left, top] = [crop.columns.start, crop.rows.start].map(f64::from);
    PixelRect::from_edges(
        source.min_x() + left,
        source.min_y() + top,
        source.max_x() + left,
        source.max_y() + top,
    )
}
