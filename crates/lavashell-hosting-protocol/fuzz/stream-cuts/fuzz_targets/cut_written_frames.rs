// SPDX-License-Identifier: GPL-3.0-only
#![forbid(unsafe_code)]
#![no_main]

use lavashell_hosting_protocol::{Frame, FrameReader};
use lavashell_hosting_protocol_stream_cuts::CutStream;
use lavashell_test_frame_streams::{
    MessagePart, PausingStream, read_frame_after_pauses, write_stream,
};
use libfuzzer_sys::fuzz_target;

fn same_kind(part: &MessagePart<String>, frame: &Frame<'_>) -> bool {
    matches!(
        (part, frame),
        (MessagePart::Head(_), Frame::Head(_))
            | (MessagePart::Element(_), Frame::Element(_))
            | (MessagePart::End, Frame::End)
    )
}

fuzz_target!(|stream: CutStream<Vec<MessagePart<String>>>| {
    let written = write_stream(&stream.sent);
    assert!(
        written.is_ok(),
        "the writer fails on {:?}: {written:?}",
        stream.sent
    );
    let sent = written.unwrap_or_default();
    let mut whole = FrameReader::new(sent.as_slice());
    let mut cut = FrameReader::new(PausingStream::new(&sent, &stream.pieces));
    for part in &stream.sent {
        let expected = whole.read_frame();
        assert!(
            matches!(&expected, Ok(Some(frame)) if same_kind(part, frame)),
            "{part:?} reads back as {expected:?}"
        );
        read_frame_after_pauses(&mut cut, |read| assert_eq!(read, expected));
    }
    assert_eq!(whole.read_frame(), Ok(None));
    read_frame_after_pauses(&mut cut, |read| assert_eq!(read, Ok(None)));
});
