// SPDX-License-Identifier: GPL-3.0-only
#![forbid(unsafe_code)]
#![no_main]

use lavashell_draw_image::ImageFileFormat;
use lavashell_draw_image_decoders::decode_after_signature;
use libfuzzer_sys::fuzz_target;

fuzz_target!(|data: &[u8]| decode_after_signature(ImageFileFormat::Jpeg, data));
