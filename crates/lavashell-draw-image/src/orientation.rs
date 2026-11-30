// SPDX-License-Identifier: GPL-3.0-only
use crate::encoded::ImageSize;
use crate::error::ImageFileError;
use lavashell_draw::{PixelExtent, WorkingImage};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Orientation {
    Upright,
    MirroredLeftToRight,
    Turned180,
    MirroredTopToBottom,
    Transposed,
    Turned90Clockwise,
    Transversed,
    Turned270Clockwise,
}

impl Orientation {
    // https://www.cipa.jp/std/documents/e/DC-008-Translation-2019-E.pdf
    const fn from_exif_value(value: u32) -> Option<Self> {
        match value {
            1 => Some(Self::Upright),
            2 => Some(Self::MirroredLeftToRight),
            3 => Some(Self::Turned180),
            4 => Some(Self::MirroredTopToBottom),
            5 => Some(Self::Transposed),
            6 => Some(Self::Turned90Clockwise),
            7 => Some(Self::Transversed),
            8 => Some(Self::Turned270Clockwise),
            _ => None,
        }
    }

    pub(crate) fn in_exif(tiff: Option<&[u8]>) -> Self {
        tiff.and_then(|tiff| exif::Reader::new().read_raw(tiff.to_vec()).ok())
            .and_then(|exif| {
                let field = exif.get_field(exif::Tag::Orientation, exif::In::PRIMARY)?;
                field.value.get_uint(0)
            })
            .and_then(Self::from_exif_value)
            .unwrap_or(Self::Upright)
    }
}

struct PixelOrder {
    transposed: bool,
    mirrored_x: bool,
    mirrored_y: bool,
}

impl PixelOrder {
    const fn of(orientation: Orientation) -> Self {
        let (transposed, mirrored_x, mirrored_y) = match orientation {
            Orientation::Upright => (false, false, false),
            Orientation::MirroredLeftToRight => (false, true, false),
            Orientation::MirroredTopToBottom => (false, false, true),
            Orientation::Turned180 => (false, true, true),
            Orientation::Transposed => (true, false, false),
            Orientation::Turned90Clockwise => (true, false, true),
            Orientation::Turned270Clockwise => (true, true, false),
            Orientation::Transversed => (true, true, true),
        };
        Self {
            transposed,
            mirrored_x,
            mirrored_y,
        }
    }
}

pub(crate) fn oriented_size(stored: ImageSize, orientation: Orientation) -> ImageSize {
    if PixelOrder::of(orientation).transposed {
        ImageSize {
            width: stored.height,
            height: stored.width,
        }
    } else {
        stored
    }
}

pub(crate) fn oriented(
    stored: &WorkingImage,
    orientation: Orientation,
) -> Result<WorkingImage, ImageFileError> {
    let order = PixelOrder::of(orientation);
    let (width, height) = (stored.extent().width(), stored.extent().height());
    let shown = oriented_size(ImageSize { width, height }, orientation);
    let stored_pixel = |x: u32, y: u32| {
        let (along_x, along_y) = if order.transposed { (y, x) } else { (x, y) };
        stored.pixel(
            if order.mirrored_x {
                width - 1 - along_x
            } else {
                along_x
            },
            if order.mirrored_y {
                height - 1 - along_y
            } else {
                along_y
            },
        )
    };
    let pixels = (0..shown.height)
        .flat_map(|y| (0..shown.width).map(move |x| (x, y)))
        .map(|(x, y)| stored_pixel(x, y))
        .collect();
    let extent = PixelExtent::new(shown.width, shown.height)
        .map_err(|source| ImageFileError::Extent { source })?;
    WorkingImage::from_pixels(extent, pixels)
        .map_err(|source| ImageFileError::DecodedSampleCount { source })
}
