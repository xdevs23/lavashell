// SPDX-License-Identifier: GPL-3.0-only
use super::OutgoingHostMessage;
use super::session::Session;
use crate::host::GuestDetached;
use lavashell_error_chain::message_chain;
use lavashell_hosting_protocol::{
    AttachedInput, AttachedOutput, FrameReader, FrameWriter, GuestToHost, HelloReader,
    SocketReader, SocketWriteError, SocketWriter,
};

pub(super) struct Handshake {
    hello: HelloReader<AttachedInput<GuestToHost>>,
    output: AttachedOutput,
    queued: Vec<OutgoingHostMessage>,
}

pub(super) enum HandshakeProgress {
    Waiting(Box<Handshake>),
    Done(Box<Session>),
}

impl Handshake {
    pub(super) fn new(input: AttachedInput<GuestToHost>, output: AttachedOutput) -> Self {
        Self {
            hello: HelloReader::new(FrameReader::new(input)),
            output,
            queued: Vec::new(),
        }
    }

    pub(super) fn queue(&mut self, message: OutgoingHostMessage) {
        self.queued.push(message);
    }

    pub(super) fn read(mut self) -> Result<HandshakeProgress, GuestDetached> {
        let offered = match self.hello.read_guest_hello() {
            Ok(offered) => offered,
            Err(error) if error.waits_for_input() => {
                return Ok(HandshakeProgress::Waiting(Box::new(self)));
            }
            Err(error) => return Err(GuestDetached::Handshake(error)),
        };
        let answered = offered.answer(&mut FrameWriter::new(&mut self.output));
        let sent = self.output.send();
        let agreed = match answered {
            Ok(agreed) => agreed,
            Err(refused) => {
                if let Err(unsent) = sent {
                    log::debug!(
                        "cannot send the refused handshake to the guest: {}",
                        message_chain(unsent)
                    );
                }
                return Err(GuestDetached::Handshake(refused));
            }
        };
        let sending = sent
            .map_err(SocketWriteError::Send)
            .map_err(GuestDetached::Write)?;
        let reader = SocketReader::new(self.hello.into_frames(), agreed);
        let writer = SocketWriter::new(FrameWriter::new(self.output), agreed);
        Session::begin(reader, writer, sending, self.queued)
            .map(Box::new)
            .map(HandshakeProgress::Done)
    }
}
