// SPDX-License-Identifier: GPL-3.0-only

use crate::fixtures::present_now;
use crate::{TestError, guest_reader, handed_buffers, released};
use lavashell_hosting_protocol::{
    AgreedVersion, AttachmentIndex, AttachmentOutOfOrder, FrameReader, FrameWriter, GuestMessage,
    GuestToHost, HostMessage, HostToGuest, MessageReadError, MessageReader, MessageWriteError,
    MessageWriter,
};
use lavashell_test_frame_streams::{
    GuestSend, MessagePart, ReceivedGuestRead, agree_in_memory, encode, receive_guest_reads,
    receive_host_messages, write_guest_stream, write_stream,
};

const GUEST_MESSAGE: u8 = 0;

struct OutOfOrderCase<Message> {
    in_order: Vec<Message>,
    out_of_order: Message,
    refusal: AttachmentOutOfOrder,
}

fn not_next(expected: u64, found: u64) -> AttachmentOutOfOrder {
    AttachmentOutOfOrder::NotNext {
        expected: AttachmentIndex(expected),
        found: AttachmentIndex(found),
    }
}

fn guest_cases() -> [OutOfOrderCase<GuestMessage>; 3] {
    [
        OutOfOrderCase {
            in_order: Vec::new(),
            out_of_order: present_now(7, Some(1)),
            refusal: not_next(0, 1),
        },
        OutOfOrderCase {
            in_order: vec![present_now(7, Some(0)), present_now(7, None)],
            out_of_order: present_now(7, Some(0)),
            refusal: not_next(1, 0),
        },
        OutOfOrderCase {
            in_order: vec![present_now(7, Some(0))],
            out_of_order: present_now(7, Some(2)),
            refusal: not_next(1, 2),
        },
    ]
}

fn host_cases() -> Result<[OutOfOrderCase<HostMessage>; 4], TestError> {
    Ok([
        OutOfOrderCase {
            in_order: Vec::new(),
            out_of_order: handed_buffers(7, [0, 2])?,
            refusal: not_next(1, 2),
        },
        OutOfOrderCase {
            in_order: Vec::new(),
            out_of_order: handed_buffers(7, [0, 0])?,
            refusal: not_next(1, 0),
        },
        OutOfOrderCase {
            in_order: vec![handed_buffers(7, [0])?],
            out_of_order: released(7, Some(0)),
            refusal: not_next(1, 0),
        },
        OutOfOrderCase {
            in_order: Vec::new(),
            out_of_order: released(7, Some(1)),
            refusal: not_next(0, 1),
        },
    ])
}

fn host_stream<'message>(
    agreed: AgreedVersion,
    messages: impl IntoIterator<Item = &'message HostMessage>,
) -> Result<Vec<u8>, TestError> {
    let mut sent = Vec::new();
    let mut writer = MessageWriter::<_, HostToGuest>::new(FrameWriter::new(&mut sent), agreed);
    for message in messages {
        writer.write_message(message)?;
    }
    drop(writer);
    Ok(sent)
}

fn assert_refused(written: &Result<(), MessageWriteError>, refusal: AttachmentOutOfOrder) {
    assert!(
        matches!(
            written,
            Err(MessageWriteError::AttachmentOutOfOrder(refused)) if *refused == refusal
        ),
        "{written:?}"
    );
}

fn next_attachment(in_order: impl Iterator<Item = AttachmentIndex>) -> u64 {
    in_order.last().map_or(0, |last| last.0 + 1)
}

#[test]
fn a_guest_writer_refuses_an_attachment_out_of_order_puts_no_byte_of_it_on_the_stream_and_goes_on()
-> Result<(), TestError> {
    let agreed = agree_in_memory()?;
    for case in guest_cases() {
        let next = next_attachment(case.in_order.iter().flat_map(GuestMessage::attachments));
        let mut stream = Vec::new();
        let mut writer =
            MessageWriter::<_, GuestToHost>::new(FrameWriter::new(&mut stream), agreed);
        for message in case.in_order.iter().cloned() {
            writer.write_message(message)?;
        }
        assert_refused(&writer.write_message(case.out_of_order), case.refusal);
        writer.write_message(present_now(7, Some(next)))?;
        drop(writer);
        let expected_sends = (case.in_order.into_iter())
            .chain([present_now(7, Some(next))])
            .map(GuestSend::Message)
            .collect();
        assert_eq!(stream, write_guest_stream(agreed, expected_sends)?);
    }
    Ok(())
}

#[test]
fn a_host_writer_refuses_an_attachment_out_of_order_puts_no_byte_of_it_on_the_stream_and_goes_on()
-> Result<(), TestError> {
    let agreed = agree_in_memory()?;
    for case in host_cases()? {
        let next = next_attachment(case.in_order.iter().flat_map(HostMessage::attachments));
        let mut stream = Vec::new();
        let mut writer =
            MessageWriter::<_, HostToGuest>::new(FrameWriter::new(&mut stream), agreed);
        for message in &case.in_order {
            writer.write_message(message)?;
        }
        assert_refused(&writer.write_message(&case.out_of_order), case.refusal);
        writer.write_message(&released(7, Some(next)))?;
        drop(writer);
        let resumed = released(7, Some(next));
        let expected = case.in_order.iter().chain([&resumed]);
        assert_eq!(stream, host_stream(agreed, expected)?);
    }
    Ok(())
}

#[test]
fn guest_attachments_on_the_wire_that_skip_or_repeat_an_index_fail_and_latch()
-> Result<(), TestError> {
    let agreed = agree_in_memory()?;
    for case in guest_cases() {
        let all = [case.in_order.clone(), vec![case.out_of_order]].concat();
        let heads: Vec<_> = (all.iter())
            .map(|message| MessagePart::Head((GUEST_MESSAGE, message)))
            .collect();
        let sent = write_stream(&heads)?;
        let mut reader = guest_reader(&sent, agreed);
        let received = receive_guest_reads(&mut reader);
        let arrived: Vec<_> = (case.in_order.iter())
            .map(|message| ReceivedGuestRead::Message(encode(message)))
            .collect();
        assert_eq!(received.items, arrived);
        assert_eq!(
            received.failure,
            Some(MessageReadError::AttachmentOutOfOrder(case.refusal))
        );
        assert_eq!(reader.read().err(), Some(MessageReadError::AfterFailure));
    }
    Ok(())
}

#[test]
fn host_attachments_on_the_wire_that_skip_or_repeat_an_index_fail_and_latch()
-> Result<(), TestError> {
    let agreed = agree_in_memory()?;
    for case in host_cases()? {
        let heads: Vec<_> = (case.in_order.iter())
            .chain([&case.out_of_order])
            .map(MessagePart::Head)
            .collect();
        let sent = write_stream(&heads)?;
        let mut reader =
            MessageReader::<_, HostToGuest>::new(FrameReader::new(sent.as_slice()), agreed);
        let received = receive_host_messages(&mut reader);
        assert_eq!(received.items, case.in_order);
        assert_eq!(
            received.failure,
            Some(MessageReadError::AttachmentOutOfOrder(case.refusal))
        );
        assert_eq!(reader.read().err(), Some(MessageReadError::AfterFailure));
    }
    Ok(())
}

#[test]
fn host_attachments_count_on_from_buffers_to_release_fences() -> Result<(), TestError> {
    let agreed = agree_in_memory()?;
    let in_order = [
        handed_buffers(7, [0, 1, 2])?,
        released(7, None),
        released(7, Some(3)),
        handed_buffers(8, [4])?,
    ];
    let sent = host_stream(agreed, &in_order)?;
    let received = receive_host_messages(&mut MessageReader::new(
        FrameReader::new(sent.as_slice()),
        agreed,
    ));
    assert_eq!(received.items, in_order);
    assert_eq!(received.failure, None);
    Ok(())
}
