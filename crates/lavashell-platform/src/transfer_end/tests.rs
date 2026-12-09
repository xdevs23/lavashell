// SPDX-License-Identifier: GPL-3.0-only
use super::*;
use crate::{PipeProgress, PipeReadBuffer, PipeReadError, PipeWriteBuffer};

#[test]
fn reading_waits_while_the_writer_is_open_and_ends_once_it_closes() -> io::Result<()> {
    let (mut reader, mut writer) = open_transfer_pipe();
    let mut received = [0; 4];
    let waited = reader.read(&mut received).map_err(|error| error.kind());
    assert_eq!(waited, Err(io::ErrorKind::WouldBlock));
    writer.write_all(b"data")?;
    drop(writer);
    assert_eq!(reader.read(&mut received)?, 4);
    assert_eq!(&received, b"data");
    assert_eq!(reader.read(&mut received)?, 0);
    Ok(())
}

#[test]
fn writing_fails_once_the_reader_is_gone() {
    let (reader, mut writer) = open_transfer_pipe();
    drop(reader);
    let refused = writer.write(b"data").map_err(|error| error.kind());
    assert_eq!(refused, Err(io::ErrorKind::BrokenPipe));
}

#[test]
fn pipe_buffers_carry_binary_data_through_the_pipe() -> Result<(), PipeReadError> {
    let expected: Vec<u8> = (0..=u8::MAX).cycle().take(5000).collect();
    let (mut reader, mut writer) = open_transfer_pipe();
    let mut received = PipeReadBuffer::default();
    assert_eq!(received.read_from(&mut reader)?, PipeProgress::Pending);
    let mut sent = PipeWriteBuffer::new(Arc::from(expected.as_slice()));
    let written = sent.write_to(&mut writer).map_err(PipeReadError::Read)?;
    assert_eq!(written, PipeProgress::Complete);
    assert_eq!(received.read_from(&mut reader)?, PipeProgress::Pending);
    drop(writer);
    assert_eq!(received.read_from(&mut reader)?, PipeProgress::Complete);
    assert_eq!(received.into_bytes(), expected);
    Ok(())
}
