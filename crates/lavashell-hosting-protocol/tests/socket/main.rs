// SPDX-License-Identifier: GPL-3.0-only
#![forbid(unsafe_code)]

#[path = "../attached_messages/mod.rs"]
mod attached_messages;
#[path = "../fixtures/mod.rs"]
mod fixtures;
mod non_blocking;
mod peer_faults;
mod round_trip;
mod writer_refusals;

use lavashell_core::input_method::{SessionId, TextCommand};
use lavashell_core::units::NumberError;
use lavashell_hosting_protocol::{
    AgreedVersion, AttachedInput, AttachedOutput, AttachedRead, BaseNotFinished, FrameReader,
    FrameWriteError, FrameWriter, GuestHello, GuestMessage, GuestRead, GuestToHost, HandshakeError,
    HelloReader, HostMessage, HostToGuest, ListLengthOutsideBounds, MessageWriteError,
    MessageWriter, SceneRevision, SendProgress, SocketReadError, SocketReader, SocketSendError,
    SocketWriteError, SocketWriter, TextInput,
};
use rustix::event::EventfdFlags;
use rustix::fs::MemfdFlags;
use rustix::net::{SendAncillaryBuffer, SendAncillaryMessage, SendFlags};
use std::fs::File;
use std::io::{self, IoSlice};
use std::mem::MaybeUninit;
use std::os::fd::{AsFd, BorrowedFd, OwnedFd};
use std::os::unix::fs::FileExt;
use std::os::unix::net::UnixStream;

#[derive(Debug, thiserror::Error)]
enum TestError {
    #[error(transparent)]
    Io(#[from] io::Error),
    #[error(transparent)]
    Errno(#[from] rustix::io::Errno),
    #[error(transparent)]
    Handshake(#[from] HandshakeError),
    #[error(transparent)]
    FrameWrite(#[from] FrameWriteError),
    #[error(transparent)]
    MessageWrite(#[from] MessageWriteError),
    #[error(transparent)]
    SocketSend(#[from] SocketSendError),
    #[error(transparent)]
    SocketWrite(#[from] SocketWriteError),
    #[error(transparent)]
    SocketRead(#[from] SocketReadError),
    #[error(transparent)]
    ListLength(#[from] ListLengthOutsideBounds),
    #[error(transparent)]
    Number(#[from] NumberError),
    #[error(transparent)]
    SceneBase(#[from] BaseNotFinished<SceneRevision>),
    #[error("the reader returned {0}")]
    Unexpected(&'static str),
}

struct Connection {
    host_reader: SocketReader<GuestToHost>,
    host_writer: SocketWriter<HostToGuest>,
    guest_reader: SocketReader<HostToGuest>,
    guest_writer: SocketWriter<GuestToHost>,
    host_socket: UnixStream,
    guest_socket: UnixStream,
    agreed: AgreedVersion,
}

fn connect() -> Result<Connection, TestError> {
    let (host, guest) = UnixStream::pair()?;
    let mut guest_output = AttachedOutput::new(guest.try_clone()?);
    GuestHello::CURRENT.write_to(&mut FrameWriter::new(&mut guest_output))?;
    assert_eq!(guest_output.send()?, SendProgress::AllSent);
    let mut host_hello = HelloReader::new(FrameReader::new(AttachedInput::new(host.try_clone()?)));
    let mut host_frames = FrameWriter::new(AttachedOutput::new(host.try_clone()?));
    let agreed = host_hello.read_guest_hello()?.answer(&mut host_frames)?;
    let mut host_writer = SocketWriter::new(host_frames, agreed);
    assert_eq!(host_writer.send()?, SendProgress::AllSent);
    let mut guest_hello =
        HelloReader::new(FrameReader::new(AttachedInput::new(guest.try_clone()?)));
    let guest_agreed = guest_hello.read_host_answer(GuestHello::CURRENT)?;
    Ok(Connection {
        host_reader: SocketReader::new(host_hello.into_frames(), agreed),
        host_writer,
        guest_reader: SocketReader::new(guest_hello.into_frames(), guest_agreed),
        guest_writer: SocketWriter::new(FrameWriter::new(guest_output), guest_agreed),
        host_socket: host,
        guest_socket: guest,
        agreed,
    })
}

fn memfd_holding(contents: &[u8]) -> Result<OwnedFd, TestError> {
    let memory = File::from(rustix::fs::memfd_create(
        "handed-buffer",
        MemfdFlags::CLOEXEC,
    )?);
    memory.write_all_at(contents, 0)?;
    Ok(memory.into())
}

fn contents_of(memory: OwnedFd, length: usize) -> Result<Vec<u8>, TestError> {
    let mut contents = vec![0; length];
    File::from(memory).read_exact_at(&mut contents, 0)?;
    Ok(contents)
}

fn host_message_bytes(
    agreed: AgreedVersion,
    messages: &[HostMessage],
) -> Result<Vec<u8>, TestError> {
    let mut bytes = Vec::new();
    let mut writer = MessageWriter::<_, HostToGuest>::new(FrameWriter::new(&mut bytes), agreed);
    for message in messages {
        writer.write_message(message)?;
    }
    drop(writer);
    Ok(bytes)
}

fn guest_message_bytes(
    agreed: AgreedVersion,
    messages: impl IntoIterator<Item = GuestMessage>,
) -> Result<Vec<u8>, TestError> {
    let mut bytes = Vec::new();
    let mut writer = MessageWriter::<_, GuestToHost>::new(FrameWriter::new(&mut bytes), agreed);
    for message in messages {
        writer.write_message(message)?;
    }
    drop(writer);
    Ok(bytes)
}

fn long_text(round: u64) -> HostMessage {
    HostMessage::Text(TextInput {
        session: SessionId(round),
        command: TextCommand::Commit("x".repeat(16 * 1024)),
    })
}

fn next_host_message(
    reader: &mut SocketReader<HostToGuest>,
) -> Result<AttachedRead<HostMessage>, TestError> {
    reader
        .read()?
        .ok_or(TestError::Unexpected("the end of the stream"))
}

fn next_guest_message(
    reader: &mut SocketReader<GuestToHost>,
) -> Result<AttachedRead<GuestRead>, TestError> {
    reader
        .read()?
        .ok_or(TestError::Unexpected("the end of the stream"))
}

#[derive(Debug, PartialEq, Eq)]
struct FileIdentity {
    device: rustix::fs::Dev,
    inode: u64,
}

fn identity_of(file: impl AsFd) -> Result<FileIdentity, TestError> {
    let status = rustix::fs::fstat(file)?;
    Ok(FileIdentity {
        device: status.st_dev,
        inode: status.st_ino,
    })
}

fn fence_counting(count: u64) -> Result<OwnedFd, TestError> {
    let fence = rustix::event::eventfd(0, EventfdFlags::CLOEXEC)?;
    let bytes = count.to_ne_bytes();
    assert_eq!(rustix::io::write(&fence, &bytes)?, bytes.len());
    Ok(fence)
}

fn count_of(fence: impl AsFd) -> Result<u64, TestError> {
    let mut bytes = [0; size_of::<u64>()];
    assert_eq!(rustix::io::read(fence, &mut bytes)?, bytes.len());
    Ok(u64::from_ne_bytes(bytes))
}

fn only_one<Item>(items: Vec<Item>) -> Result<Item, TestError> {
    let mut items = items.into_iter();
    match (items.next(), items.next()) {
        (Some(item), None) => Ok(item),
        (None, _) => Err(TestError::Unexpected("nothing")),
        (Some(_), Some(_)) => Err(TestError::Unexpected("more than one item")),
    }
}

fn send_raw(
    socket: &UnixStream,
    bytes: &[u8],
    attachments: &[BorrowedFd<'_>],
) -> Result<(), TestError> {
    let mut space = vec![MaybeUninit::uninit(); rustix::cmsg_space!(ScmRights(attachments.len()))];
    let mut control = SendAncillaryBuffer::new(&mut space);
    if !attachments.is_empty() {
        assert!(control.push(SendAncillaryMessage::ScmRights(attachments)));
    }
    let sent = rustix::net::sendmsg(
        socket,
        &[IoSlice::new(bytes)],
        &mut control,
        SendFlags::NOSIGNAL,
    )?;
    assert_eq!(sent, bytes.len());
    Ok(())
}
