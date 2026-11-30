// SPDX-License-Identifier: GPL-3.0-only
#![forbid(unsafe_code)]

use lavashell_draw_image::{EncodedImage, ImageFileFormat, LargestImage};

const LARGEST_FUZZED_IMAGE: LargestImage = LargestImage { side: 1024 };
const SOLID_JPEG: &[u8] = include_bytes!("../../../src/tests/solid.jpg");
// https://www.w3.org/Graphics/JPEG/itu-t81.pdf
const APPLICATION_SEGMENT_1: [u8; 2] = [0xff, 0xe1];
// https://www.cipa.jp/std/documents/e/DC-008-Translation-2019-E.pdf
const EXIF_IDENTIFIER: &[u8] = b"Exif\0\0";

fn decode_file(file: &[u8]) {
    let Ok(image) = EncodedImage::read(file) else {
        return;
    };
    let size = image.size();
    if let Ok(decoded) = image.decode(size, LARGEST_FUZZED_IMAGE) {
        let extent = decoded.extent();
        assert_eq!((extent.width(), extent.height()), (size.width, size.height));
    }
}

pub fn decode_after_signature(format: ImageFileFormat, data: &[u8]) {
    decode_file(&[format.signature(), data].concat());
}

pub fn decode_jpeg_with_exif(tiff: &[u8]) {
    let segment_length = size_of::<u16>() + EXIF_IDENTIFIER.len() + tiff.len();
    let Ok(segment_length) = u16::try_from(segment_length) else {
        return;
    };
    let (start_of_image, rest) = SOLID_JPEG.split_at(ImageFileFormat::Jpeg.signature().len());
    decode_file(
        &[
            start_of_image,
            &APPLICATION_SEGMENT_1,
            &segment_length.to_be_bytes(),
            EXIF_IDENTIFIER,
            tiff,
            rest,
        ]
        .concat(),
    );
}
