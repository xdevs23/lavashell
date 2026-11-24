// SPDX-License-Identifier: GPL-3.0-only

use crate::header::{FrameKind, Header};
use crate::test_support::{
    Interruption, MessagePart, PausingStream, Piece, read_frame_after_pauses, write_stream,
};
use crate::{
    Fields, FieldsDecodeError, Frame, FrameReadError, FrameReader, FrameWriteError, FrameWriter,
};
use serde::{Deserialize, Serialize};
use std::io::{self, BufRead, Write};

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
enum ViewChange {
    Scene { frame: u64, layout: u64 },
    InsertGroup { id: u64 },
    InsertBackground { id: u64, parent: u64 },
    Fill { width: f64, height: f64 },
    Text(String),
}

#[derive(Debug, PartialEq, thiserror::Error)]
enum MessagePartReadError {
    #[error(transparent)]
    Frame(#[from] FrameReadError),
    #[error(transparent)]
    Fields(#[from] FieldsDecodeError),
}

#[derive(Debug, thiserror::Error)]
enum TestError {
    #[error(transparent)]
    Write(#[from] FrameWriteError),
    #[error(transparent)]
    Read(#[from] MessagePartReadError),
    #[error(transparent)]
    EncodeHeader(#[from] postcard::Error),
}

fn read_next(
    reader: &mut FrameReader<impl BufRead>,
) -> Result<Option<MessagePart<ViewChange>>, MessagePartReadError> {
    Ok(reader
        .read_frame()?
        .map(MessagePart::try_from)
        .transpose()?)
}

fn read_stream(stream: impl BufRead) -> Result<Vec<MessagePart<ViewChange>>, MessagePartReadError> {
    let mut reader = FrameReader::new(stream);
    std::iter::from_fn(|| read_next(&mut reader).transpose()).collect()
}

fn scene_of_one_row() -> Vec<MessagePart<ViewChange>> {
    vec![
        MessagePart::Head(ViewChange::Scene {
            frame: 48211,
            layout: 37,
        }),
        MessagePart::Element(ViewChange::InsertGroup { id: 1 }),
        MessagePart::Element(ViewChange::InsertBackground { id: 2, parent: 1 }),
        MessagePart::Element(ViewChange::Fill {
            width: 360.0,
            height: 56.0,
        }),
        MessagePart::Element(ViewChange::Text("Summer party 2026 (final).pdf".to_owned())),
        MessagePart::End,
        MessagePart::End,
    ]
}

fn one_byte_pieces(sent: &[u8], arrives_after: Interruption) -> Vec<Piece> {
    vec![
        Piece {
            arrives_after,
            length: 1
        };
        sent.len()
    ]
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
fn each_frame_returns_once_its_last_byte_arrives_and_a_pause_inside_a_frame_loses_no_byte()
-> Result<(), TestError> {
    let scene = scene_of_one_row();
    let sent = write_stream(&scene)?;
    let pieces = one_byte_pieces(&sent, Interruption::Pause);
    let mut reader = FrameReader::new(PausingStream::new(&sent, &pieces));
    let reads_until_every_sent_byte_arrived = sent.len() + scene.len();
    let paused = Err(FrameReadError::Read(io::ErrorKind::WouldBlock.into()).into());
    let received = (0..reads_until_every_sent_byte_arrived)
        .map(|_| read_next(&mut reader))
        .filter(|read| *read != paused)
        .collect::<Result<Vec<_>, _>>()?;
    assert_eq!(received, scene.into_iter().map(Some).collect::<Vec<_>>());
    Ok(())
}

#[test]
fn a_signal_during_a_read_loses_no_byte() -> Result<(), TestError> {
    let scene = scene_of_one_row();
    let sent = write_stream(&scene)?;
    let pieces = one_byte_pieces(&sent, Interruption::Signal);
    assert_eq!(read_stream(PausingStream::new(&sent, &pieces))?, scene);
    Ok(())
}

#[test]
fn a_stream_that_ends_inside_a_frame_fails() -> Result<(), TestError> {
    let frame = write_stream(&[MessagePart::Element(ViewChange::InsertGroup { id: 1 })])?;
    for end in 1..frame.len() {
        assert_eq!(
            FrameReader::new(&frame[..end]).read_frame(),
            Err(FrameReadError::Read(io::ErrorKind::UnexpectedEof.into()))
        );
    }
    Ok(())
}

#[test]
fn a_stream_that_pauses_then_ends_inside_a_frame_fails() -> Result<(), TestError> {
    let frame = write_stream(&[MessagePart::Element(ViewChange::InsertGroup { id: 1 })])?;
    let one_pause_per_byte = one_byte_pieces(&frame, Interruption::Pause);
    for end in 1..frame.len() {
        let pause_before_each_byte_and_the_end = &one_pause_per_byte[..=end];
        let mut reader = FrameReader::new(PausingStream::new(
            &frame[..end],
            pause_before_each_byte_and_the_end,
        ));
        read_frame_after_pauses(&mut reader, |read| {
            assert_eq!(
                read,
                Err(FrameReadError::Read(io::ErrorKind::UnexpectedEof.into()))
            );
        });
    }
    Ok(())
}

#[test]
fn a_pausing_stream_hands_out_each_piece_after_its_interruption() {
    let pieces = [
        Piece {
            arrives_after: Interruption::Pause,
            length: 2,
        },
        Piece {
            arrives_after: Interruption::Signal,
            length: 0,
        },
        Piece {
            arrives_after: Interruption::Pause,
            length: 3,
        },
    ];
    let mut stream = PausingStream::new(&[1, 2, 3, 4, 5, 6], &pieces);
    let hand_out_next = || {
        let handed_out = stream.fill_buf().map(<[u8]>::to_vec);
        stream.consume(handed_out.as_ref().map_or(0, Vec::len));
        handed_out.map_err(|error| error.kind())
    };
    assert_eq!(
        std::iter::repeat_with(hand_out_next)
            .take(7)
            .collect::<Vec<_>>(),
        [
            Err(io::ErrorKind::WouldBlock),
            Ok(vec![1, 2]),
            Err(io::ErrorKind::Interrupted),
            Err(io::ErrorKind::WouldBlock),
            Ok(vec![3, 4, 5]),
            Ok(vec![6]),
            Ok(vec![]),
        ]
    );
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
