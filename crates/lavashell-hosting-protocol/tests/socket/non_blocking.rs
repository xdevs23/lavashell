// SPDX-License-Identifier: GPL-3.0-only

use crate::attached_messages::{handed_buffers, released};
use crate::{
    TestError, connect, contents_of, count_of, fence_counting, host_message_bytes, long_text,
    memfd_holding, only_one, send_raw,
};
use lavashell_hosting_protocol::{
    AttachedRead, HostMessage, HostToGuest, SendProgress, SocketReader,
};
use std::os::fd::{AsFd, BorrowedFd};
use std::slice;

fn drain_until_waiting(
    reader: &mut SocketReader<HostToGuest>,
) -> Result<Vec<AttachedRead<HostMessage>>, TestError> {
    let mut received = Vec::new();
    loop {
        match reader.read() {
            Ok(Some(read)) => received.push(read),
            Ok(None) => return Err(TestError::Unexpected("the end of the stream")),
            Err(error) if error.waits_for_input() => return Ok(received),
            Err(error) => return Err(error.into()),
        }
    }
}

#[test]
fn queued_frames_and_attachments_cross_a_full_socket_in_order() -> Result<(), TestError> {
    let mut connection = connect()?;
    connection.host_socket.set_nonblocking(true)?;
    connection.guest_socket.set_nonblocking(true)?;
    rustix::net::sockopt::set_socket_send_buffer_size(&connection.host_socket, 0)?;
    let rounds = 0..4;
    let fences = (rounds.clone())
        .map(|round| fence_counting(round + 1))
        .collect::<Result<Vec<_>, _>>()?;
    let mut expected = Vec::new();
    let mut progress = Vec::new();
    for (round, fence) in rounds.zip(&fences) {
        let text = long_text(round);
        progress.push(connection.host_writer.write_message(&text, &[])?);
        let release = released(7, Some(round));
        progress.push((connection.host_writer).write_message(&release, &[fence.as_fd()])?);
        expected.extend([text, release]);
    }
    assert!(progress.contains(&SendProgress::WaitsForWritable));

    let mut received = Vec::new();
    let mut sends = Vec::new();
    while received.len() < expected.len() {
        let sent = connection.host_writer.send()?;
        let arrived = drain_until_waiting(&mut connection.guest_reader)?;
        if sent == SendProgress::AllSent && arrived.is_empty() {
            return Err(TestError::Unexpected(
                "no message after everything was sent",
            ));
        }
        sends.push(sent);
        received.extend(arrived);
    }
    assert!(sends.contains(&SendProgress::WaitsForWritable));
    assert_eq!(received.len(), expected.len());
    for (received, expected) in received.into_iter().zip(expected) {
        assert_eq!(received.read, expected);
        if let HostMessage::Released(release) = &received.read {
            let fence = only_one(received.attachments)?;
            assert_eq!(
                release.after.map(|index| index.0 + 1),
                Some(count_of(fence)?)
            );
        } else {
            assert!(received.attachments.is_empty());
        }
    }
    Ok(())
}

#[test]
fn an_attachment_waits_with_its_frame_until_the_rest_of_the_frame_arrives() -> Result<(), TestError>
{
    let mut connection = connect()?;
    connection.guest_socket.set_nonblocking(true)?;
    let answer = handed_buffers(7, [0])?;
    let bytes = host_message_bytes(connection.agreed, slice::from_ref(&answer))?;
    let (first_part, rest) = bytes.split_at(bytes.len() / 2);
    let memory = memfd_holding(b"split")?;
    send_raw(&connection.host_socket, first_part, &[memory.as_fd()])?;
    let arrived = drain_until_waiting(&mut connection.guest_reader)?;
    assert!(arrived.is_empty());
    send_raw(&connection.host_socket, rest, &[])?;
    let arrived = drain_until_waiting(&mut connection.guest_reader)?;
    let handed = only_one(arrived)?;
    assert_eq!(handed.read, answer);
    assert_eq!(contents_of(only_one(handed.attachments)?, 5)?, b"split");
    Ok(())
}

#[test]
fn the_most_buffers_a_frame_hands_out_cross_a_full_socket_in_order() -> Result<(), TestError> {
    let mut connection = connect()?;
    connection.host_socket.set_nonblocking(true)?;
    connection.guest_socket.set_nonblocking(true)?;
    rustix::net::sockopt::set_socket_send_buffer_size(&connection.host_socket, 0)?;
    let filling = long_text(0);
    assert_eq!(
        connection.host_writer.write_message(&filling, &[])?,
        SendProgress::WaitsForWritable
    );
    let counts = 1..=u64::from(u8::MAX);
    let fences = (counts.clone())
        .map(fence_counting)
        .collect::<Result<Vec<_>, _>>()?;
    let borrowed: Vec<BorrowedFd<'_>> = fences.iter().map(AsFd::as_fd).collect();
    let answer = handed_buffers(7, counts.clone().map(|count| count - 1))?;
    assert_eq!(
        connection.host_writer.write_message(&answer, &borrowed)?,
        SendProgress::WaitsForWritable
    );

    let mut received = Vec::new();
    let mut sends = Vec::new();
    while received.len() < 2 {
        let sent = connection.host_writer.send()?;
        let arrived = drain_until_waiting(&mut connection.guest_reader)?;
        if sent == SendProgress::AllSent && arrived.is_empty() {
            return Err(TestError::Unexpected(
                "no message after everything was sent",
            ));
        }
        sends.push(sent);
        received.extend(arrived);
    }
    assert!(sends.contains(&SendProgress::WaitsForWritable));
    assert_eq!(sends.last(), Some(&SendProgress::AllSent));
    let mut received = received.into_iter();
    let (Some(filled), Some(handed), None) = (received.next(), received.next(), received.next())
    else {
        return Err(TestError::Unexpected("other than two messages"));
    };
    assert_eq!(filled.read, filling);
    assert!(filled.attachments.is_empty());
    assert_eq!(handed.read, answer);
    let arrived_counts = (handed.attachments.into_iter())
        .map(count_of)
        .collect::<Result<Vec<_>, _>>()?;
    assert_eq!(arrived_counts, counts.collect::<Vec<_>>());
    Ok(())
}
