// SPDX-License-Identifier: GPL-3.0-only
use super::framing::{VisiblePart, visible_part};
use super::{BridgeError, Recording};
use lavashell_core::scene::tree::ImageLeaf;
use lavashell_draw::{ImageBrush, ImageSampling, ImageSource, LeafDraft};

pub(super) fn record(
    recording: &Recording<'_>,
    image: &ImageLeaf,
    leaf: &mut LeafDraft,
) -> Result<(), BridgeError> {
    let decoded = image.image();
    let Some(visible) = visible_part(image.destination(), image.frame(), decoded.dimensions())?
    else {
        return Ok(());
    };
    leaf.draw_image(ImageBrush {
        image: ImageSource::Decoded {
            image: recording.images().handle_of(decoded)?,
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
