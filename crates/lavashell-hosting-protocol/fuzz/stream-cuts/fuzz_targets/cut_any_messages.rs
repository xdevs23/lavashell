// SPDX-License-Identifier: GPL-3.0-only
#![forbid(unsafe_code)]
#![no_main]

use lavashell_hosting_protocol::{
    FrameReader, HandshakeError, HostMessage, MessageReadError, MessageReader,
};
use lavashell_hosting_protocol_stream_cuts::CutStream;
use lavashell_test_frame_streams::{
    Encoded, PausingStream, Received, agree_in_memory, encode, receive_guest_reads,
    receive_host_messages,
};
use libfuzzer_sys::fuzz_target;

fn encoded_host_messages(
    received: Received<HostMessage>,
) -> (Vec<Encoded>, Option<MessageReadError>) {
    (
        received.items.iter().map(encode).collect(),
        received.failure,
    )
}

fn read_alike_whole_and_cut(stream: &CutStream<Vec<u8>>) -> Result<(), HandshakeError> {
    let agreed = agree_in_memory()?;
    let whole = || FrameReader::new(stream.sent.as_slice());
    let cut = || FrameReader::new(PausingStream::new(&stream.sent, &stream.pieces));

    let mut whole_guest = MessageReader::new(whole(), agreed);
    let mut cut_guest = MessageReader::new(cut(), agreed);
    let whole_reads = receive_guest_reads(&mut whole_guest);
    let cut_reads = receive_guest_reads(&mut cut_guest);
    if cut_reads.failure.is_some() {
        assert!(matches!(
            cut_guest.read(),
            Err(MessageReadError::AfterFailure)
        ));
    }
    assert_eq!(cut_reads, whole_reads);

    let mut whole_host = MessageReader::new(whole(), agreed);
    let mut cut_host = MessageReader::new(cut(), agreed);
    let whole_messages = receive_host_messages(&mut whole_host);
    let cut_messages = receive_host_messages(&mut cut_host);
    if cut_messages.failure.is_some() {
        assert!(matches!(
            cut_host.read(),
            Err(MessageReadError::AfterFailure)
        ));
    }
    assert_eq!(
        encoded_host_messages(cut_messages),
        encoded_host_messages(whole_messages)
    );
    Ok(())
}

fuzz_target!(|stream: CutStream<Vec<u8>>| {
    let read = read_alike_whole_and_cut(&stream);
    assert!(
        read.is_ok(),
        "the guest and the host fail to agree: {read:?}"
    );
});
