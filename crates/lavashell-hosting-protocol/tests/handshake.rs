// SPDX-License-Identifier: GPL-3.0-only
#![forbid(unsafe_code)]

use lavashell_core::view::Cursor;
use lavashell_hosting_protocol::{
    FieldsDecodeError, FrameReader, FrameWriteError, FrameWriter, GuestHello, GuestMessage,
    GuestRead, GuestToHost, HandshakeError, HelloReader, MessageReader, MessageWriteError,
    MessageWriter, SupportedVersions, UnsupportedVersion,
};
use lavashell_test_frame_streams::{Interruption, MessagePart, PausingStream, Piece, write_stream};

#[derive(Debug, thiserror::Error)]
enum TestError {
    #[error(transparent)]
    Handshake(#[from] HandshakeError),
    #[error(transparent)]
    Write(#[from] FrameWriteError),
    #[error(transparent)]
    Message(#[from] MessageWriteError),
    #[error(transparent)]
    Encode(#[from] postcard::Error),
    #[error(transparent)]
    Read(#[from] lavashell_hosting_protocol::MessageReadError),
    #[error("the reader returned {0}")]
    Unexpected(&'static str),
}

fn written(
    write: impl FnOnce(&mut FrameWriter<&mut Vec<u8>>) -> Result<(), TestError>,
) -> Result<Vec<u8>, TestError> {
    let mut stream = Vec::new();
    write(&mut FrameWriter::new(&mut stream))?;
    Ok(stream)
}

#[test]
fn a_guest_of_the_current_version_and_the_host_agree_on_that_version() -> Result<(), TestError> {
    let hello = written(|frames| Ok(GuestHello::CURRENT.write_to(frames)?))?;
    let mut answer = Vec::new();
    let host = HelloReader::new(FrameReader::new(hello.as_slice()))
        .read_guest_hello()?
        .answer(&mut FrameWriter::new(&mut answer))?;
    let guest = HelloReader::new(FrameReader::new(answer.as_slice()))
        .read_host_answer(GuestHello::CURRENT)?;
    assert_eq!(host, guest);
    assert_eq!(host.version(), SupportedVersions::HOST.newest());
    Ok(())
}

#[test]
fn a_guest_newer_than_the_host_is_refused_on_both_ends_with_the_versions_of_the_host()
-> Result<(), TestError> {
    let hello = write_stream(&[MessagePart::Head(u32::MAX)])?;
    let mut answer = Vec::new();
    let offered = HelloReader::new(FrameReader::new(hello.as_slice())).read_guest_hello()?;
    let refused_by_host = offered.answer(&mut FrameWriter::new(&mut answer));
    let refusal = UnsupportedVersion {
        offered: offered.version(),
        supported: SupportedVersions::HOST,
    };
    assert!(matches!(
        refused_by_host,
        Err(HandshakeError::Unsupported(refused)) if refused == refusal
    ));
    assert!(offered.version() > SupportedVersions::HOST.newest());
    let refused_to_guest =
        HelloReader::new(FrameReader::new(answer.as_slice())).read_host_answer(offered);
    assert!(matches!(
        refused_to_guest,
        Err(HandshakeError::Unsupported(refused)) if refused == refusal
    ));
    Ok(())
}

#[test]
fn a_hello_of_version_zero_fails_to_decode() -> Result<(), TestError> {
    let hello = write_stream(&[MessagePart::Head(0_u32)])?;
    assert!(matches!(
        HelloReader::new(FrameReader::new(hello.as_slice())).read_guest_hello(),
        Err(HandshakeError::Decode(FieldsDecodeError::Decode(_)))
    ));
    Ok(())
}

#[test]
fn a_refusal_whose_oldest_version_is_newer_than_its_newest_fails_to_decode() -> Result<(), TestError>
{
    let refused = 1_u8;
    let answer = write_stream(&[MessagePart::Head((refused, 2_u32, 1_u32))])?;
    assert!(matches!(
        HelloReader::new(FrameReader::new(answer.as_slice())).read_host_answer(GuestHello::CURRENT),
        Err(HandshakeError::Decode(FieldsDecodeError::Decode(_)))
    ));
    Ok(())
}

#[test]
fn a_stream_that_starts_with_an_element_or_an_end_has_no_hello() -> Result<(), TestError> {
    let element = write_stream(&[MessagePart::Element(1_u32)])?;
    let end = write_stream(&[MessagePart::<u32>::End])?;
    for stream in [element, end] {
        assert!(matches!(
            HelloReader::new(FrameReader::new(stream.as_slice())).read_guest_hello(),
            Err(HandshakeError::NotAHello)
        ));
        assert!(matches!(
            HelloReader::new(FrameReader::new(stream.as_slice()))
                .read_host_answer(GuestHello::CURRENT),
            Err(HandshakeError::NotAHello)
        ));
    }
    Ok(())
}

#[test]
fn a_stream_that_ends_before_the_answer_fails() {
    assert!(matches!(
        HelloReader::new(FrameReader::new([].as_slice())).read_host_answer(GuestHello::CURRENT),
        Err(HandshakeError::Ended)
    ));
}

#[test]
fn a_hello_arriving_one_byte_after_each_pause_is_read_whole() -> Result<(), TestError> {
    let hello = written(|frames| Ok(GuestHello::CURRENT.write_to(frames)?))?;
    let pieces = vec![
        Piece {
            arrives_after: Interruption::Pause,
            length: 1
        };
        hello.len()
    ];
    let mut hellos = HelloReader::new(FrameReader::new(PausingStream::new(&hello, &pieces)));
    let mut pauses = 0;
    let read = loop {
        match hellos.read_guest_hello() {
            Err(error) if error.waits_for_input() => pauses += 1,
            read => break read,
        }
    };
    assert_eq!(read?, GuestHello::CURRENT);
    assert_eq!(pauses, hello.len());
    Ok(())
}

#[test]
fn only_a_pause_waits_for_input() {
    let refusal = HandshakeError::Unsupported(UnsupportedVersion {
        offered: GuestHello::CURRENT.version(),
        supported: SupportedVersions::HOST,
    });
    for error in [HandshakeError::Ended, HandshakeError::NotAHello, refusal] {
        assert!(!error.waits_for_input());
    }
}

#[test]
fn messages_written_right_behind_the_hello_are_read_after_it() -> Result<(), TestError> {
    let mut answer = Vec::new();
    let hello = written(|frames| Ok(GuestHello::CURRENT.write_to(frames)?))?;
    let host_agreed = HelloReader::new(FrameReader::new(hello.as_slice()))
        .read_guest_hello()?
        .answer(&mut FrameWriter::new(&mut answer))?;
    let mut stream = Vec::new();
    let mut frames = FrameWriter::new(&mut stream);
    GuestHello::CURRENT.write_to(&mut frames)?;
    let guest_agreed = HelloReader::new(FrameReader::new(answer.as_slice()))
        .read_host_answer(GuestHello::CURRENT)?;
    MessageWriter::<_, GuestToHost>::new(frames, guest_agreed)
        .write_message(GuestMessage::Cursor(Cursor::Text))?;
    let mut hellos = HelloReader::new(FrameReader::new(stream.as_slice()));
    assert_eq!(hellos.read_guest_hello()?, GuestHello::CURRENT);
    let mut reader = MessageReader::<_, GuestToHost>::new(hellos.into_frames(), host_agreed);
    let Some(GuestRead::Message(message)) = reader.read()? else {
        return Err(TestError::Unexpected("no message"));
    };
    assert_eq!(message, GuestMessage::Cursor(Cursor::Text));
    assert!(reader.read()?.is_none());
    Ok(())
}

#[test]
fn a_failed_handshake_fails_every_later_read_even_when_a_hello_follows() -> Result<(), TestError> {
    let mut stream = write_stream(&[MessagePart::<u32>::End])?;
    stream.extend(written(|frames| Ok(GuestHello::CURRENT.write_to(frames)?))?);
    let mut hellos = HelloReader::new(FrameReader::new(stream.as_slice()));
    assert!(matches!(
        hellos.read_guest_hello(),
        Err(HandshakeError::NotAHello)
    ));
    assert!(matches!(
        hellos.read_guest_hello(),
        Err(HandshakeError::AfterFailure)
    ));
    let mut answers = HelloReader::new(FrameReader::new(stream.as_slice()));
    assert!(matches!(
        answers.read_host_answer(GuestHello::CURRENT),
        Err(HandshakeError::NotAHello)
    ));
    assert!(matches!(
        answers.read_host_answer(GuestHello::CURRENT),
        Err(HandshakeError::AfterFailure)
    ));
    Ok(())
}

#[test]
fn a_refused_version_fails_every_later_read_of_the_answer() -> Result<(), TestError> {
    let hello = write_stream(&[MessagePart::Head(u32::MAX)])?;
    let mut answer = Vec::new();
    let offered = HelloReader::new(FrameReader::new(hello.as_slice())).read_guest_hello()?;
    assert!(offered.answer(&mut FrameWriter::new(&mut answer)).is_err());
    answer.extend(write_stream(&[MessagePart::Head(0_u8)])?);
    let mut answers = HelloReader::new(FrameReader::new(answer.as_slice()));
    assert!(matches!(
        answers.read_host_answer(offered),
        Err(HandshakeError::Unsupported(_))
    ));
    assert!(matches!(
        answers.read_host_answer(offered),
        Err(HandshakeError::AfterFailure)
    ));
    Ok(())
}
