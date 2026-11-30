// SPDX-License-Identifier: GPL-3.0-only
use super::framing::{VisiblePart, visible_part};
use super::{BridgeError, Recording};
use lavashell_core::prelude::{Image, Rect};
use lavashell_draw::{ImageBrush, ImageSampling, ImageSource, LeafDraft};

pub(super) fn record(
    recording: &Recording<'_>,
    image: &Image,
    destination: Rect,
    frame: Rect,
    leaf: &mut LeafDraft,
) -> Result<(), BridgeError> {
    let Some(visible) = visible_part(destination, frame, image.dimensions())? else {
        return Ok(());
    };
    leaf.draw_image(ImageBrush {
        image: ImageSource::Decoded {
            image: recording.images().handle_of(image)?,
            sampling: sampling_for(&visible, recording.local_pixel_size()),
        },
        source: visible.source,
        destination: visible.destination,
    });
    Ok(())
}

fn sampling_for(visible: &VisiblePart, local_pixel_size: f64) -> ImageSampling {
    let shrinks = |source: f64, destination: f64| source * local_pixel_size > destination;
    let (source, destination) = (visible.source, visible.destination);
    if shrinks(source.width(), destination.width())
        || shrinks(source.height(), destination.height())
    {
        ImageSampling::Mipmapped
    } else {
        ImageSampling::Linear
    }
}
