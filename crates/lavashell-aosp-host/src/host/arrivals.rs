// SPDX-License-Identifier: GPL-3.0-only
#![forbid(unsafe_code)]
use lavashell_actor::{Closed, Merge, Receiver, Sender, mailbox};
use rustix::event::{EventfdFlags, PollFd, PollFlags, eventfd, poll};
use rustix::io::{Errno, retry_on_intr};
use std::os::fd::OwnedFd;
use std::sync::Arc;

pub(crate) type WorkerEnded = Arc<dyn Fn() + Send + Sync>;

pub(crate) struct Arrivals<T: Merge> {
    event: Arc<OwnedFd>,
    arrived: Receiver<T>,
}

pub(crate) struct Arrived<T> {
    pub(crate) items: Vec<T>,
    pub(crate) senders: Senders,
}

pub(crate) enum Senders {
    Remain,
    Gone,
}

pub(crate) fn polled_mailbox<T: Merge>() -> Result<(Sender<T>, Arrivals<T>), Errno> {
    let event = Arc::new(eventfd(0, EventfdFlags::CLOEXEC | EventfdFlags::NONBLOCK)?);
    let (sender, arrived) = mailbox();
    let signalled = Arc::clone(&event);
    arrived.on_arrival(move || announce_arrival(&signalled));
    Ok((sender, Arrivals { event, arrived }))
}

fn announce_arrival(event: &OwnedFd) {
    match rustix::io::write(event, &1_u64.to_ne_bytes()) {
        Ok(_) | Err(Errno::AGAIN) => {}
        Err(error) => log::warn!("cannot announce an arrival to the polling thread: {error}"),
    }
}

pub(crate) fn wait_for_ready<'descriptor, S>(
    sources: impl IntoIterator<Item = (S, PollFd<'descriptor>)>,
) -> Result<Vec<S>, Errno> {
    let (sources, mut descriptors): (Vec<_>, Vec<_>) = sources.into_iter().unzip();
    let ready = retry_on_intr(|| poll(&mut descriptors, None))?;
    Ok((sources.into_iter().zip(&descriptors))
        .filter(|(_, descriptor)| !descriptor.revents().is_empty())
        .map(|(source, _)| source)
        .take(ready)
        .collect())
}

impl<T: Merge> Arrivals<T> {
    pub(crate) fn poll_fd(&self) -> PollFd<'_> {
        PollFd::new(&*self.event, PollFlags::IN)
    }

    pub(crate) fn take(&self) -> Result<Arrived<T>, Errno> {
        let mut counter = 0_u64.to_ne_bytes();
        match rustix::io::read(&*self.event, &mut counter) {
            Ok(_) | Err(Errno::AGAIN) => {}
            Err(error) => return Err(error),
        }
        let mut items = Vec::new();
        loop {
            let senders = match self.arrived.take_arrived() {
                Ok(taken) if taken.is_empty() => Senders::Remain,
                Ok(taken) => {
                    items.extend(taken);
                    continue;
                }
                Err(Closed) => Senders::Gone,
            };
            return Ok(Arrived { items, senders });
        }
    }
}

pub(crate) struct EndNotice(pub(crate) WorkerEnded);

impl Drop for EndNotice {
    fn drop(&mut self) {
        (self.0)();
    }
}

#[cfg(test)]
mod tests;
