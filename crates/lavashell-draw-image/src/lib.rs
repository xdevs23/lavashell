// SPDX-License-Identifier: GPL-3.0-only
#![forbid(unsafe_code)]

mod bgra;
mod encoded;
mod error;
mod jpeg_file;
mod orientation;
mod png_file;
mod png_writing;
mod rgba;
mod samples;

pub use bgra::decode_premultiplied_srgb_bgra;
pub use encoded::{EncodedImage, ImageFileFormat, ImageSize, LargestImage};
pub use error::{ImageFileError, UnsupportedPngSamples};
pub use png_writing::encode_png;
pub use rgba::{decode_premultiplied_srgb_rgba, decode_straight_srgb_rgba};

#[cfg(test)]
mod tests;
