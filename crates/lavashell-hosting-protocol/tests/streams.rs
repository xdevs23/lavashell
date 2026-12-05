// SPDX-License-Identifier: GPL-3.0-only
#![forbid(unsafe_code)]

use lavashell_hosting_protocol::{FieldsDecodeError, FrameReadError, FrameReader, FrameWriteError};
use lavashell_test_frame_streams::{
    Interruption, MessagePart, PausingStream, Piece, read_frame_after_pauses, write_stream,
};
use serde::{Deserialize, Serialize};
use std::io::{self, BufRead};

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
