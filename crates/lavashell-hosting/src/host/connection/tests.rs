// SPDX-License-Identifier: GPL-3.0-only
use super::Connection;
use crate::host::ConnectError;
use crate::host::arrival::Arrival;
use lavashell_actor::{Closed, Receiver, mailbox};
use lavashell_core::geometry::Point;
use lavashell_core::view::InputEvent;
use lavashell_hosting_protocol::{
    AttachedInput, AttachedOutput, ForwardedInput, FrameReader, FrameWriter, GuestHello, GuestList,
    HandshakeError, HelloReader, HostMessage, HostToGuest, InputSequence, ListPull, SendProgress,
    SocketReadError, SocketReader, SocketSendError,
};
use rustix::net::sockopt::{
    set_socket_recv_buffer_size, set_socket_send_buffer_size, socket_recv_buffer_size,
    socket_send_buffer_size,
};
use std::io;
use std::num::TryFromIntError;
use std::os::unix::net::UnixStream;

#[derive(Debug, thiserror::Error)]
enum TestError {
    #[error("cannot set up the socket pair")]
    Socket(#[from] io::Error),
    #[error("cannot read or set the buffer size of a socket")]
    SocketBuffer(#[from] rustix::io::Errno),
    #[error("cannot start the connection")]
    Connect(#[from] ConnectError),
    #[error("the connection is closed")]
    Closed(#[from] Closed),
    #[error("cannot send the hello of the guest")]
    SendHello(#[from] SocketSendError),
    #[error("the handshake failed")]
    Handshake(#[from] HandshakeError),
    #[error("cannot read what the host sent")]
    Read(#[from] SocketReadError),
    #[error("the socket buffers hold more bytes than input sequences can count")]
    BufferSize(#[from] TryFromIntError),
    #[error("the host closed the socket before sending every message")]
    EndedEarly,
}

fn pull(list: GuestList, count: u32) -> HostMessage {
    HostMessage::Pull(ListPull { list, count })
}

fn forwarded_move(sequence: u64) -> HostMessage {
    HostMessage::Input(ForwardedInput {
        sequence: InputSequence(sequence),
        event: InputEvent::Move(Point::default()),
    })
}

fn detaches(arrivals: &Receiver<Arrival>) -> usize {
    arrivals.take_arrived().map_or(0, |arrived| {
        (arrived.iter())
            .filter(|arrival| matches!(arrival, Arrival::Detached(_)))
            .count()
    })
}

#[test]
fn dropping_a_connection_right_after_a_send_ends_its_thread_while_the_guest_stays_silent()
-> Result<(), TestError> {
    let (host_end, silent_guest) = UnixStream::pair()?;
    let (arriving, arrivals) = mailbox();
    let connection = Connection::start(host_end, arriving)?;
    connection.send(pull(GuestList::Scene, 1))?;
    drop(connection);
    assert_eq!(detaches(&arrivals), 0);
    drop(silent_guest);
    Ok(())
}

#[test]
fn messages_to_a_guest_that_stops_reading_wait_in_the_host_and_arrive_in_order()
-> Result<(), TestError> {
    let (host_end, guest_end) = UnixStream::pair()?;
    set_socket_send_buffer_size(&host_end, usize::MIN)?;
    set_socket_recv_buffer_size(&guest_end, usize::MIN)?;
    let unread_bytes = socket_send_buffer_size(&host_end)? + socket_recv_buffer_size(&guest_end)?;
    let (arriving, arrivals) = mailbox();
    let connection = Connection::start(host_end, arriving)?;
    let mut output = AttachedOutput::new(guest_end.try_clone()?);
    GuestHello::CURRENT.write_to(&mut FrameWriter::new(&mut output))?;
    assert_eq!(output.send()?, SendProgress::AllSent);
    let input = AttachedInput::<HostToGuest>::new(guest_end.try_clone()?);
    let mut hello = HelloReader::new(FrameReader::new(input));
    let agreed = hello.read_host_answer(GuestHello::CURRENT)?;
    let sequences = 0..u64::try_from(unread_bytes)?;
    for sequence in sequences.clone() {
        connection.send(forwarded_move(sequence))?;
    }

    let mut reader = SocketReader::new(hello.into_frames(), agreed);
    let mut read = || -> Result<HostMessage, TestError> {
        Ok(reader.read()?.ok_or(TestError::EndedEarly)?.read)
    };
    assert_eq!(read()?, pull(GuestList::Scene, u32::MAX));
    for sequence in sequences {
        assert_eq!(read()?, forwarded_move(sequence));
    }
    drop(connection);
    assert_eq!(detaches(&arrivals), 0);
    Ok(())
}
