// SPDX-License-Identifier: GPL-3.0-only
#![forbid(unsafe_code)]
#![no_main]

use lavashell_hosting_protocol::FrameReader;
use lavashell_hosting_protocol::test_support::{PausingStream, read_frame_after_pauses};
use lavashell_hosting_protocol_stream_cuts::CutStream;
use libfuzzer_sys::fuzz_target;

fuzz_target!(|stream: CutStream<Vec<u8>>| {
    let mut whole = FrameReader::new(stream.sent.as_slice());
    let mut cut = FrameReader::new(PausingStream::new(&stream.sent, &stream.pieces));
    loop {
        let expected = whole.read_frame();
        let stream_goes_on = matches!(expected, Ok(Some(_)));
        read_frame_after_pauses(&mut cut, |read| assert_eq!(read, expected));
        if !stream_goes_on {
            break;
        }
    }
});
