// SPDX-License-Identifier: GPL-3.0-only
mod handshake;
pub(super) mod list_intake;
mod session;
#[cfg(test)]
mod tests;

use super::arrival::Arrival;
use super::{ConnectError, GuestDetached};
use crate::socket_poll::{SocketReadiness, poll_through_interrupts, socket_interest};
use crate::wake::Wake;
use handshake::{Handshake, HandshakeProgress};
use lavashell_actor::{Closed, Receiver, Sender, mailbox};
use lavashell_hosting_protocol::SendProgress;
use lavashell_hosting_protocol::{AttachedInput, AttachedOutput, HostMessage};
use rustix::event::{PollFd, PollFlags};
use std::os::unix::net::UnixStream;
use std::sync::Arc;
use std::thread::{self, JoinHandle};

pub(super) struct Connection {
    outgoing: Option<Sender<HostMessage>>,
    thread: Option<JoinHandle<()>>,
}

impl Connection {
    pub(super) fn start(
        socket: UnixStream,
        arrivals: Sender<Arrival>,
    ) -> Result<Self, ConnectError> {
        socket
            .set_nonblocking(true)
            .map_err(ConnectError::NonBlocking)?;
        let input = AttachedInput::new(socket.try_clone().map_err(ConnectError::Duplicate)?);
        let output = AttachedOutput::new(socket.try_clone().map_err(ConnectError::Duplicate)?);
        let wake = Arc::new(Wake::new().map_err(ConnectError::Wake)?);
        let (outgoing, queued) = mailbox();
        let waking = Arc::clone(&wake);
        queued.on_arrival(move || waking.signal());
        let served = Served {
            socket,
            wake,
            queued,
            arrivals,
        };
        let thread = thread::Builder::new()
            .name("hosted guest".to_owned())
            .spawn(move || served.serve(Handshake::new(input, output)))
            .map_err(ConnectError::Spawn)?;
        Ok(Self {
            outgoing: Some(outgoing),
            thread: Some(thread),
        })
    }

    pub(super) fn send(&self, message: HostMessage) -> Result<(), Closed> {
        (self.outgoing.as_ref()).ok_or(Closed)?.push(message)
    }
}

impl Drop for Connection {
    fn drop(&mut self) {
        drop(self.outgoing.take());
        if let Some(thread) = self.thread.take()
            && thread.join().is_err()
        {
            log::error!("the thread that served the guest panicked");
        }
    }
}

struct Served {
    socket: UnixStream,
    wake: Arc<Wake>,
    queued: Receiver<HostMessage>,
    arrivals: Sender<Arrival>,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Flow {
    Serving,
    Stopped,
}

struct Readiness {
    socket: SocketReadiness,
    woken: bool,
}

impl Served {
    fn serve(self, handshake: Handshake) {
        let panic_notice = PanicNotice(self.arrivals.clone());
        let served = self.serve_until_failure(handshake);
        drop(panic_notice);
        if let Err(detached) = served
            && self.arrive(Arrival::Detached(detached)) == Flow::Stopped
        {
            log::debug!("the connection to the guest failed after the host ended");
        }
    }

    fn serve_until_failure(&self, mut handshake: Handshake) -> Result<(), GuestDetached> {
        let mut session = loop {
            let ready = self.wait(SendProgress::AllSent)?;
            let queued = |message| {
                handshake.queue(message);
                Ok(())
            };
            if ready.woken && self.take_queued(queued)? == Flow::Stopped {
                return Ok(());
            }
            if ready.socket.readable() {
                handshake = match handshake.read()? {
                    HandshakeProgress::Waiting(waiting) => *waiting,
                    HandshakeProgress::Done(session) => break session,
                };
            }
        };
        if session.read(|arrival| self.arrive(arrival))? == Flow::Stopped {
            return Ok(());
        }
        loop {
            let ready = self.wait(session.sending())?;
            if ready.woken && self.take_queued(|message| session.write(&message))? == Flow::Stopped
            {
                return Ok(());
            }
            if ready.socket.writable() {
                session.send()?;
            }
            if ready.socket.readable()
                && session.read(|arrival| self.arrive(arrival))? == Flow::Stopped
            {
                return Ok(());
            }
        }
    }

    fn wait(&self, sending: SendProgress) -> Result<Readiness, GuestDetached> {
        let mut watched = [
            PollFd::new(&self.socket, socket_interest(sending)),
            PollFd::new(&*self.wake, PollFlags::IN),
        ];
        poll_through_interrupts(&mut watched, None).map_err(GuestDetached::Wait)?;
        let [socket, wake] = &watched;
        let woken = wake.revents().contains(PollFlags::IN);
        if woken {
            self.wake.clear().map_err(GuestDetached::Wait)?;
        }
        Ok(Readiness {
            socket: SocketReadiness::of(socket),
            woken,
        })
    }

    fn take_queued(
        &self,
        mut write: impl FnMut(HostMessage) -> Result<(), GuestDetached>,
    ) -> Result<Flow, GuestDetached> {
        loop {
            let Ok(queued) = self.queued.take_arrived() else {
                return Ok(Flow::Stopped);
            };
            if queued.is_empty() {
                return Ok(Flow::Serving);
            }
            queued.into_iter().try_for_each(&mut write)?;
        }
    }

    fn arrive(&self, arrival: Arrival) -> Flow {
        match self.arrivals.push(arrival) {
            Ok(()) => Flow::Serving,
            Err(Closed) => Flow::Stopped,
        }
    }
}

struct PanicNotice(Sender<Arrival>);

impl Drop for PanicNotice {
    fn drop(&mut self) {
        if thread::panicking()
            && self
                .0
                .push(Arrival::Detached(GuestDetached::Panicked))
                .is_err()
        {
            log::debug!("the thread serving the guest panicked after the host ended");
        }
    }
}
