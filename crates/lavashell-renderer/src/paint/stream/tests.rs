// SPDX-License-Identifier: GPL-3.0-only
use super::*;
use lavashell_draw::{ColorPrimaries, ExternalAlpha, SampledTransfer};

const fn srgb_encoded(alpha: ExternalAlpha) -> ExternalColor {
    ExternalColor {
        primaries: ColorPrimaries::Srgb,
        transfer: SampledTransfer::Srgb,
        alpha,
    }
}

fn frame(stream: &StreamId, generation: u64) -> StreamImage {
    StreamImage {
        stream: stream.clone(),
        generation,
        size: PixelSize {
            width: 4,
            height: 2,
        },
    }
}

#[test]
fn a_stream_image_shows_the_external_image_and_colour_of_the_frame_bound_for_its_generation() {
    let stream = StreamId::default();
    let mut streams = StreamFrames::default();
    assert_eq!(
        streams.image_of(&frame(&stream, 1)),
        Err(MissingStreamFrame::Unbound)
    );
    let crop = PixelRange {
        columns: 1..5,
        rows: 2..4,
    };
    let premultiplied = srgb_encoded(ExternalAlpha::Premultiplied);
    let first = BoundStreamImage {
        image: streams.bind(&frame(&stream, 1), crop.clone(), premultiplied),
        crop: crop.clone(),
        color: premultiplied,
    };
    assert_eq!(streams.image_of(&frame(&stream, 1)), Ok(&first));
    let opaque = srgb_encoded(ExternalAlpha::Undefined);
    let second = BoundStreamImage {
        image: streams.bind(&frame(&stream, 2), crop.clone(), opaque),
        crop,
        color: opaque,
    };
    assert_eq!(second.image, first.image);
    assert_eq!(
        streams.image_of(&frame(&stream, 1)),
        Err(MissingStreamFrame::Stale)
    );
    assert_eq!(streams.image_of(&frame(&stream, 2)), Ok(&second));
    streams.retire(&stream);
    assert_eq!(
        streams.image_of(&frame(&stream, 2)),
        Err(MissingStreamFrame::Unbound)
    );
}
