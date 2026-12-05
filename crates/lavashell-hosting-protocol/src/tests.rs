// SPDX-License-Identifier: GPL-3.0-only

use crate::header::{FrameKind, Header};
use crate::{
    Fields, FieldsDecodeError, Frame, FrameReadError, FrameReader, FrameWriteError, FrameWriter,
};
use std::io::{self, Write};

#[derive(Debug, thiserror::Error)]
enum TestError {
    #[error(transparent)]
    Write(#[from] FrameWriteError),
    #[error(transparent)]
    EncodeHeader(#[from] postcard::Error),
}

struct ClosedPipe;

impl Write for ClosedPipe {
    fn write(&mut self, _bytes: &[u8]) -> io::Result<usize> {
        Err(io::ErrorKind::BrokenPipe.into())
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

#[test]
fn a_frame_is_its_kind_then_its_payload_length_then_its_payload() -> Result<(), TestError> {
    let stream = [0, 1, 5, 1, 1, 7, 2];
    let mut written = Vec::new();
    let mut writer = FrameWriter::new(&mut written);
    writer.write_head(&5_u8)?;
    writer.write_element(&7_u8)?;
    writer.write_end()?;
    assert_eq!(written, stream);
    let mut reader = FrameReader::new(stream.as_slice());
    assert_eq!(reader.read_frame(), Ok(Some(Frame::Head(Fields(&[5])))));
    assert_eq!(reader.read_frame(), Ok(Some(Frame::Element(Fields(&[7])))));
    assert_eq!(reader.read_frame(), Ok(Some(Frame::End)));
    assert_eq!(reader.read_frame(), Ok(None));
    Ok(())
}

#[test]
fn a_frame_with_a_length_beyond_the_stream_fails_without_reserving_memory_for_it()
-> Result<(), TestError> {
    let header = Header {
        kind: FrameKind::Element,
        payload_length: usize::MAX,
    };
    assert_eq!(
        FrameReader::new(header.encode(Vec::new())?.as_slice()).read_frame(),
        Err(FrameReadError::Read(io::ErrorKind::UnexpectedEof.into()))
    );
    Ok(())
}

#[test]
fn an_unknown_kind_fails_before_the_reader_reads_past_it() {
    let mut reader = FrameReader::new([u8::MAX].as_slice());
    for _ in 0..2 {
        assert!(matches!(
            reader.read_frame(),
            Err(FrameReadError::UnknownKind(u8::MAX))
        ));
    }
}

#[test]
fn a_payload_length_longer_than_its_shortest_form_fails() {
    assert!(matches!(
        FrameReader::new([1, 0x80, 0x00].as_slice()).read_frame(),
        Err(FrameReadError::PayloadLengthNotShortest {
            written_bytes: 2,
            shortest_bytes: 1
        })
    ));
}

#[test]
fn fields_followed_by_more_bytes_fail_to_decode() {
    assert!(matches!(
        Fields(&[1, 2]).decode::<u8>(),
        Err(FieldsDecodeError::TrailingBytes { count: 1 })
    ));
}

#[test]
fn fields_too_short_for_their_type_fail_to_decode() {
    assert!(matches!(
        Fields(&[]).decode::<u8>(),
        Err(FieldsDecodeError::Decode(_))
    ));
}

#[test]
fn a_failed_write_returns_the_error_of_the_stream() {
    assert!(matches!(
        FrameWriter::new(ClosedPipe).write_end(),
        Err(FrameWriteError::Write(error)) if error.kind() == io::ErrorKind::BrokenPipe
    ));
}
