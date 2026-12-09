// SPDX-License-Identifier: GPL-3.0-only
use lavashell_actor::{Closed, Merge, MergeEffect, Outlet, Receiver, Sender, mailbox};

struct Message<M>(M);

impl<M> Merge for Message<M> {
    type Key = ();

    fn effect(&self) -> MergeEffect<()> {
        MergeEffect::Appends
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, thiserror::Error)]
pub enum Error {
    #[error("the message was not sent, because the views that handle it have ended")]
    SendMessage(#[source] Closed),
}

pub struct MessageSender<M>(Sender<Message<M>>);

impl<M> MessageSender<M> {
    pub fn send(&self, message: M) -> Result<(), Error> {
        self.0.deliver(Message(message)).map_err(Error::SendMessage)
    }
}

impl<M> Clone for MessageSender<M> {
    fn clone(&self) -> Self {
        Self(self.0.clone())
    }
}

trait MessageInbox {
    fn wake_on_arrival(&self, wake: Outlet<()>);
    fn deliver(&mut self);
}

struct HandledMessages<M, H> {
    arrived: Receiver<Message<M>>,
    handler: H,
}

impl<M, H: FnMut(M)> MessageInbox for HandledMessages<M, H> {
    fn wake_on_arrival(&self, wake: Outlet<()>) {
        self.arrived.on_arrival(move || {
            let _the_views_drop_this_receiver_before_the_inbox_closes = wake.push(());
        });
    }

    fn deliver(&mut self) {
        for Message(message) in self.arrived.take_arrived().unwrap_or_default() {
            (self.handler)(message);
        }
    }
}

#[derive(Default)]
pub(crate) struct ViewMessages(Vec<Box<dyn MessageInbox>>);

impl ViewMessages {
    pub(crate) fn add<M: Send + 'static>(
        &mut self,
        handler: impl FnMut(M) + 'static,
    ) -> MessageSender<M> {
        let (sender, arrived) = mailbox();
        self.0.push(Box::new(HandledMessages { arrived, handler }));
        MessageSender(sender)
    }

    pub(crate) fn wake_on_arrival(&self, wake: &Outlet<()>) {
        for inbox in &self.0 {
            inbox.wake_on_arrival(wake.clone());
        }
    }

    pub(crate) fn deliver(&mut self) {
        self.0.iter_mut().for_each(|inbox| inbox.deliver());
    }
}

#[cfg(test)]
mod tests;
