// SPDX-License-Identifier: GPL-3.0-only

use crate::attached_messages::{handed_buffers, released};
use crate::fixtures::present_now;
use crate::{
    TestError, connect, fence_counting, guest_message_bytes, host_message_bytes, long_text,
    send_raw,
};
use lavashell_hosting_protocol::{
    AgreedVersion, AncillaryUnreadable, AttachedInput, AttachedOutput, AttachedRead,
    AttachmentsUnmatched, FrameReadError, FrameReader, FrameWriter, GuestHello, GuestToHost,
    HandshakeError, HelloReader, HostToGuest, SendProgress, SocketReadError, SocketReader,
};
use std::io::{self, BufRead, Read};
use std::os::fd::{AsFd, BorrowedFd};
use std::os::unix::net::UnixStream;
use std::slice;

fn assert_reader_failed<Message>(
    mut read: impl FnMut() -> Result<Option<AttachedRead<Message>>, SocketReadError>,
    refusal: SocketReadError,
) {
    assert_eq!(read().err(), Some(refusal));
    assert_eq!(read().err(), Some(SocketReadError::AfterFailure));
}

fn carried_by<Failure: Copy + std::error::Error + 'static>(
    error: Option<io::Error>,
) -> Option<Failure> {
    error?.get_ref()?.downcast_ref().copied()
}

struct AnsweredWithAttachment {
    reader: SocketReader<HostToGuest>,
    host: UnixStream,
    agreed: AgreedVersion,
}

struct Answer {
    bytes: Vec<u8>,
    agreed: AgreedVersion,
    host: UnixStream,
    guest_hello: HelloReader<AttachedInput<HostToGuest>>,
}

fn answer_hello() -> Result<Answer, TestError> {
    let (host, guest) = UnixStream::pair()?;
    let mut guest_output = AttachedOutput::new(guest.try_clone()?);
    GuestHello::CURRENT.write_to(&mut FrameWriter::new(&mut guest_output))?;
    assert_eq!(guest_output.send()?, SendProgress::AllSent);
    let mut bytes = Vec::new();
    let agreed = HelloReader::new(FrameReader::new(AttachedInput::<GuestToHost>::new(
        host.try_clone()?,
    )))
    .read_guest_hello()?
    .answer(&mut FrameWriter::new(&mut bytes))?;
    Ok(Answer {
        bytes,
        agreed,
        host,
        guest_hello: HelloReader::new(FrameReader::new(AttachedInput::new(guest))),
    })
}

fn answer_hello_with(attachment: BorrowedFd<'_>) -> Result<AnsweredWithAttachment, TestError> {
    let mut answer = answer_hello()?;
    let (before_last, last) = answer.bytes.split_at(answer.bytes.len() - 1);
    send_raw(&answer.host, before_last, &[])?;
    send_raw(&answer.host, last, &[attachment])?;
    let agreed = answer.guest_hello.read_host_answer(GuestHello::CURRENT)?;
    assert_eq!(agreed, answer.agreed);
    Ok(AnsweredWithAttachment {
        reader: SocketReader::new(answer.guest_hello.into_frames(), agreed),
        host: answer.host,
        agreed,
    })
}

#[test]
fn a_frame_naming_an_attachment_that_did_not_arrive_fails_the_reader() -> Result<(), TestError> {
    let mut connection = connect()?;
    let bytes = host_message_bytes(connection.agreed, &[handed_buffers(7, [0])?])?;
    send_raw(&connection.host_socket, &bytes, &[])?;
    assert_reader_failed(
        || connection.guest_reader.read(),
        SocketReadError::Attachments(AttachmentsUnmatched::Missing {
            named: 1,
            arrived: 0,
        }),
    );
    Ok(())
}

#[test]
fn an_attachment_sent_with_a_frame_naming_none_fails_the_reader() -> Result<(), TestError> {
    let mut connection = connect()?;
    let fence = fence_counting(1)?;
    let bytes = host_message_bytes(connection.agreed, &[released(7, None)])?;
    send_raw(&connection.host_socket, &bytes, &[fence.as_fd()])?;
    assert_reader_failed(
        || connection.guest_reader.read(),
        SocketReadError::Attachments(AttachmentsUnmatched::Extra {
            named: 0,
            arrived: 1,
        }),
    );
    Ok(())
}

#[test]
fn an_attachment_left_over_when_the_stream_ends_fails_the_reader() -> Result<(), TestError> {
    let fence = fence_counting(1)?;
    let mut answered = answer_hello_with(fence.as_fd())?;
    drop(answered.host);
    assert_reader_failed(
        || answered.reader.read(),
        SocketReadError::Attachments(AttachmentsUnmatched::Unclaimed { count: 1 }),
    );
    Ok(())
}

#[test]
fn an_attachment_left_over_before_a_later_frame_fails_the_reader() -> Result<(), TestError> {
    let fence = fence_counting(1)?;
    let mut answered = answer_hello_with(fence.as_fd())?;
    let bytes = host_message_bytes(answered.agreed, &[released(7, None)])?;
    send_raw(&answered.host, &bytes, &[])?;
    assert_reader_failed(
        || answered.reader.read(),
        SocketReadError::Attachments(AttachmentsUnmatched::Unclaimed { count: 1 }),
    );
    Ok(())
}

#[test]
fn attachments_the_kernel_cuts_off_fail_the_reader() -> Result<(), TestError> {
    let mut connection = connect()?;
    rustix::net::sockopt::set_socket_passcred(&connection.guest_socket, true)?;
    let fence = fence_counting(1)?;
    let most_per_send = vec![fence.as_fd(); 253];
    let bytes = host_message_bytes(connection.agreed, &[released(7, Some(0))])?;
    send_raw(&connection.host_socket, &bytes, &most_per_send)?;
    assert_reader_failed(
        || connection.guest_reader.read(),
        SocketReadError::Ancillary(AncillaryUnreadable::Truncated),
    );
    Ok(())
}

#[test]
fn ancillary_data_other_than_attachments_fails_the_reader() -> Result<(), TestError> {
    let mut connection = connect()?;
    rustix::net::sockopt::set_socket_passcred(&connection.guest_socket, true)?;
    let bytes = host_message_bytes(connection.agreed, &[released(7, None)])?;
    send_raw(&connection.host_socket, &bytes, &[])?;
    assert_reader_failed(
        || connection.guest_reader.read(),
        SocketReadError::Ancillary(AncillaryUnreadable::NotAttachments),
    );
    Ok(())
}

#[test]
fn an_attachment_arriving_before_the_end_of_the_hello_fails_the_handshake() -> Result<(), TestError>
{
    let mut answer = answer_hello()?;
    let fence = fence_counting(1)?;
    send_raw(&answer.host, &answer.bytes, &[fence.as_fd()])?;
    let read = answer.guest_hello.read_host_answer(GuestHello::CURRENT);
    let Err(HandshakeError::Read(FrameReadError::Read(error))) = read else {
        return Err(TestError::Unexpected(
            "a handshake that did not fail reading",
        ));
    };
    assert_eq!(
        carried_by(Some(error)),
        Some(AttachmentsUnmatched::MoreThanAFrameCarries {
            most: 0,
            arrived: 1,
        })
    );
    Ok(())
}

#[test]
fn more_attachments_in_one_receive_than_a_guest_frame_carries_fail_the_reader_at_once()
-> Result<(), TestError> {
    let mut connection = connect()?;
    connection.host_socket.set_nonblocking(true)?;
    let fence = fence_counting(1)?;
    let bytes = guest_message_bytes(connection.agreed, [present_now(7, Some(0))])?;
    send_raw(&connection.guest_socket, &bytes[..1], &[fence.as_fd(); 2])?;
    assert_reader_failed(
        || connection.host_reader.read(),
        SocketReadError::Attachments(AttachmentsUnmatched::MoreThanAFrameCarries {
            most: 1,
            arrived: 2,
        }),
    );
    Ok(())
}

#[test]
fn attachments_piling_up_past_a_guest_frame_fail_the_reader_before_the_frame_ends()
-> Result<(), TestError> {
    let mut connection = connect()?;
    connection.host_socket.set_nonblocking(true)?;
    let fence = fence_counting(1)?;
    let bytes = guest_message_bytes(connection.agreed, [present_now(7, Some(0))])?;
    send_raw(&connection.guest_socket, &bytes[..1], &[fence.as_fd()])?;
    send_raw(&connection.guest_socket, &bytes[1..2], &[fence.as_fd()])?;
    assert_reader_failed(
        || connection.host_reader.read(),
        SocketReadError::Attachments(AttachmentsUnmatched::MoreThanAFrameCarries {
            most: 1,
            arrived: 2,
        }),
    );
    Ok(())
}

#[test]
fn attachments_piling_up_past_a_host_frame_fail_the_reader_before_the_frame_ends()
-> Result<(), TestError> {
    let mut connection = connect()?;
    connection.guest_socket.set_nonblocking(true)?;
    let fence = fence_counting(1)?;
    let bytes = host_message_bytes(connection.agreed, slice::from_ref(&long_text(0)))?;
    let most_per_send = vec![fence.as_fd(); 253];
    send_raw(&connection.host_socket, &bytes[..1], &most_per_send)?;
    let past_the_most = [fence.as_fd(); 3];
    send_raw(&connection.host_socket, &bytes[1..2], &past_the_most)?;
    assert_reader_failed(
        || connection.guest_reader.read(),
        SocketReadError::Attachments(AttachmentsUnmatched::MoreThanAFrameCarries {
            most: usize::from(u8::MAX),
            arrived: most_per_send.len() + past_the_most.len(),
        }),
    );
    Ok(())
}

fn assert_input_stays_failed(
    guest: &UnixStream,
    host: &UnixStream,
    failure: AncillaryUnreadable,
) -> Result<(), TestError> {
    let mut input = AttachedInput::<HostToGuest>::new(guest.try_clone()?);
    assert_eq!(carried_by(input.fill_buf().err()), Some(failure));
    rustix::net::sockopt::set_socket_passcred(guest, false)?;
    send_raw(host, b"bytes after the failure", &[])?;
    assert_eq!(carried_by(input.fill_buf().err()), Some(failure));
    let mut buffer = [0; 8];
    assert_eq!(carried_by(input.read(&mut buffer).err()), Some(failure));
    Ok(())
}

#[test]
fn attached_input_stays_failed_after_the_kernel_cuts_off_attachments() -> Result<(), TestError> {
    let (host, guest) = UnixStream::pair()?;
    rustix::net::sockopt::set_socket_passcred(&guest, true)?;
    let fence = fence_counting(1)?;
    send_raw(&host, b"cut", &vec![fence.as_fd(); 253])?;
    assert_input_stays_failed(&guest, &host, AncillaryUnreadable::Truncated)
}

#[test]
fn attached_input_stays_failed_after_ancillary_data_other_than_attachments() -> Result<(), TestError>
{
    let (host, guest) = UnixStream::pair()?;
    rustix::net::sockopt::set_socket_passcred(&guest, true)?;
    send_raw(&host, b"credentials", &[])?;
    assert_input_stays_failed(&guest, &host, AncillaryUnreadable::NotAttachments)
}
