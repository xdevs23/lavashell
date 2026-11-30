// SPDX-License-Identifier: GPL-3.0-only
#![forbid(unsafe_code)]
#![no_main]

use lavashell_draw_image_decoders::decode_jpeg_with_exif;
use libfuzzer_sys::fuzz_target;

fuzz_target!(|tiff: &[u8]| decode_jpeg_with_exif(tiff));
