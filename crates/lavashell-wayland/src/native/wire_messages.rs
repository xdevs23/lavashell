// SPDX-License-Identifier: GPL-3.0-only
use crate::sctk;
use crate::test_error::TestError;
use crate::translator::Translator;
use crate::{ConnectionError, Error};
use sctk::reexports::client::globals::{GlobalList, registry_queue_init};
use sctk::reexports::client::protocol::{wl_callback, wl_registry};
use sctk::reexports::client::{Connection, EventQueue, Proxy};
use std::io::{ErrorKind, Read, Write};
use std::os::unix::net::UnixStream;
use test_error::WireTestError;

pub(crate) mod test_error;

const WORD_SIZE: usize = size_of::<u32>();
const HEADER_SIZE: usize = 2 * WORD_SIZE;
const REGISTRY_ID: u32 = 2;
const ROUNDTRIP_CALLBACK_ID: u32 = 3;

#[derive(Debug, PartialEq, Eq)]
pub(super) struct WireMessage {
    pub(super) object: u32,
    pub(super) opcode: u16,
    pub(super) arguments: Vec<u32>,
}

impl WireMessage {
    pub(super) fn new(object: u32, opcode: u16, arguments: &[u32]) -> Self {
        Self {
            object,
            opcode,
            arguments: arguments.to_vec(),
        }
    }
}

pub(crate) struct FakeCompositor {
    pub(crate) connection: Connection,
    peer: UnixStream,
}

impl FakeCompositor {
    pub(super) fn new() -> Result<Self, TestError> {
        let (socket, peer) = UnixStream::pair().map_err(TestError::CreateSocketPair)?;
        peer.set_nonblocking(true)
            .map_err(WireTestError::ConfigureSocket)?;
        let connection = Connection::from_socket(socket)
            .map_err(ConnectionError::Connect)
            .map_err(Error::from)?;
        Ok(Self { connection, peer })
    }

    pub(crate) fn advertising(
        globals: &[(&str, u32)],
    ) -> Result<(Self, GlobalList, EventQueue<Translator>), TestError> {
        let mut compositor = Self::new()?;
        for (name, (interface, version)) in (1..).zip(globals) {
            let global = [vec![name], string_argument(interface)?, vec![*version]].concat();
            compositor.send_event(REGISTRY_ID, wl_registry::EVT_GLOBAL_OPCODE, &global)?;
        }
        compositor.send_event(ROUNDTRIP_CALLBACK_ID, wl_callback::EVT_DONE_OPCODE, &[0])?;
        let (globals, queue) = registry_queue_init::<Translator>(&compositor.connection)
            .map_err(ConnectionError::ReadGlobals)
            .map_err(Error::from)?;
        assert_ne!(compositor.flush()?, []);
        Ok((compositor, globals, queue))
    }

    pub(super) fn send_event(
        &mut self,
        object: u32,
        opcode: u16,
        arguments: &[u32],
    ) -> Result<(), TestError> {
        let bytes = encode(&WireMessage::new(object, opcode, arguments))?;
        (self.peer.write_all(&bytes)).map_err(WireTestError::WriteProtocol)?;
        Ok(())
    }

    pub(super) fn fill_requests(&self, request: &WireMessage) -> Result<(), TestError> {
        let bytes = encode(request)?;
        let socket = (self.connection.backend().poll_fd().try_clone_to_owned())
            .map_err(WireTestError::DuplicateSocket)?;
        let mut socket = UnixStream::from(socket);
        (socket.set_nonblocking(true)).map_err(WireTestError::ConfigureSocket)?;
        loop {
            match socket.write(&bytes) {
                Ok(written) => assert_eq!(written, bytes.len()),
                Err(error) if error.kind() == ErrorKind::WouldBlock => return Ok(()),
                Err(error) => return Err(WireTestError::FillRequests(error).into()),
            }
        }
    }

    pub(super) fn drain(&mut self) -> Result<Vec<WireMessage>, TestError> {
        let mut drained = read_messages(&mut self.peer)?;
        drained.extend(self.flush()?);
        Ok(drained)
    }

    pub(super) fn flush(&mut self) -> Result<Vec<WireMessage>, TestError> {
        self.connection
            .flush()
            .map_err(ConnectionError::Flush)
            .map_err(Error::from)?;
        read_messages(&mut self.peer)
    }

    pub(super) fn flush_object(&mut self, object: u32) -> Result<Vec<WireMessage>, TestError> {
        let mut messages = self.flush()?;
        messages.retain(|message| message.object == object);
        Ok(messages)
    }
}

pub(crate) fn advertised<I: Proxy>() -> (&'static str, u32) {
    let interface = I::interface();
    (interface.name, interface.version)
}

pub(super) fn string_argument(text: &str) -> Result<Vec<u32>, TestError> {
    let mut bytes = text.as_bytes().to_vec();
    bytes.push(0);
    let length = u32::try_from(bytes.len()).map_err(WireTestError::EventLength)?;
    bytes.resize(bytes.len().next_multiple_of(WORD_SIZE), 0);
    let words = bytes.as_chunks::<WORD_SIZE>().0.iter();
    Ok([length]
        .into_iter()
        .chain(words.map(|word| u32::from_ne_bytes(*word)))
        .collect())
}

fn encode(message: &WireMessage) -> Result<Vec<u8>, WireTestError> {
    let size = u16::try_from(HEADER_SIZE + message.arguments.len() * WORD_SIZE)
        .map_err(WireTestError::EventLength)?;
    let header = [
        message.object,
        (u32::from(size) << u16::BITS) | u32::from(message.opcode),
    ];
    Ok((header.iter().chain(&message.arguments))
        .flat_map(|word| word.to_ne_bytes())
        .collect())
}

fn read_messages(peer: &mut UnixStream) -> Result<Vec<WireMessage>, TestError> {
    let mut bytes = Vec::new();
    match peer.read_to_end(&mut bytes) {
        Ok(_) => {}
        Err(error) if error.kind() == ErrorKind::WouldBlock => {}
        Err(error) => return Err(WireTestError::ReadProtocol(error).into()),
    }
    let word = |bytes: &[u8]| Ok::<_, WireTestError>(u32::from_ne_bytes(bytes.try_into()?));
    let mut offset = 0;
    let mut result = Vec::new();
    while offset < bytes.len() {
        let header = word(&bytes[offset + WORD_SIZE..offset + HEADER_SIZE])?;
        let size = usize::try_from(header >> u16::BITS)?;
        assert!(size >= HEADER_SIZE && offset + size <= bytes.len());
        result.push(WireMessage {
            object: word(&bytes[offset..offset + WORD_SIZE])?,
            opcode: u16::try_from(header & u32::from(u16::MAX))?,
            arguments: bytes[offset + HEADER_SIZE..offset + size]
                .as_chunks::<WORD_SIZE>()
                .0
                .iter()
                .map(|bytes| u32::from_ne_bytes(*bytes))
                .collect(),
        });
        offset += size;
    }
    Ok(result)
}
