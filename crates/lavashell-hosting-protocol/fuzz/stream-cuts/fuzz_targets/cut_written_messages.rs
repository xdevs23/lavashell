// SPDX-License-Identifier: GPL-3.0-only
#![forbid(unsafe_code)]
#![no_main]

use lavashell_hosting_protocol::{FrameReader, GuestToHost, HostToGuest, MessageReader};
use lavashell_hosting_protocol_stream_cuts::{
    CutStream, ScriptError, Scripts, write_guest, write_host,
};
use lavashell_test_frame_streams::{
    PausingStream, agree_in_memory, encode, receive_guest_reads, receive_host_messages,
};
use libfuzzer_sys::fuzz_target;

fn read_back_as_written(scripts: &CutStream<Scripts>) -> Result<(), ScriptError> {
    let agreed = agree_in_memory()?;
    let guest = write_guest(agreed, &scripts.sent.guest)?;
    let whole = receive_guest_reads(&mut MessageReader::<_, GuestToHost>::new(
        FrameReader::new(guest.stream.as_slice()),
        agreed,
    ));
    let cut = receive_guest_reads(&mut MessageReader::<_, GuestToHost>::new(
        FrameReader::new(PausingStream::new(&guest.stream, &scripts.pieces)),
        agreed,
    ));
    assert_eq!(cut, whole);
    assert_eq!(whole.failure, None);
    guest.assert_arrived(whole.items);

    let host = write_host(agreed, &scripts.sent.host)?;
    let cut = receive_host_messages(&mut MessageReader::<_, HostToGuest>::new(
        FrameReader::new(PausingStream::new(&host.stream, &scripts.pieces)),
        agreed,
    ));
    assert_eq!(cut.failure, None);
    assert_eq!(
        cut.items.iter().map(encode).collect::<Vec<_>>(),
        host.messages
    );
    Ok(())
}

fuzz_target!(|scripts: CutStream<Scripts>| {
    let read = read_back_as_written(&scripts);
    assert!(read.is_ok(), "the scripts fail to write: {read:?}");
});
