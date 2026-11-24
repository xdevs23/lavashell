// SPDX-License-Identifier: GPL-3.0-only
#![forbid(unsafe_code)]
#![no_main]

use lavashell_hosting_protocol::FrameReader;
use lavashell_hosting_protocol::test_support::{
    MessagePart, PausingStream, read_frame_after_pauses, write_stream,
};
use lavashell_hosting_protocol_stream_cuts::CutStream;
use libfuzzer_sys::fuzz_target;

fuzz_target!(|stream: CutStream<Vec<MessagePart<String>>>| {
    let written = write_stream(&stream.sent);
    assert!(
        written.is_ok(),
        "the writer fails on {:?}: {written:?}",
        stream.sent
    );
    let sent = written.unwrap_or_default();
    let mut reader = FrameReader::new(PausingStream::new(&sent, &stream.pieces));
    for part in &stream.sent {
        read_frame_after_pauses(&mut reader, |read| {
            assert_eq!(
                read.map(|frame| frame.map(MessagePart::try_from)),
                Ok(Some(Ok(part.clone())))
            );
        });
    }
    read_frame_after_pauses(&mut reader, |read| assert_eq!(read, Ok(None)));
});
