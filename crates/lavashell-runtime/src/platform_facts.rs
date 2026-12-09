// SPDX-License-Identifier: GPL-3.0-only
use lavashell_actor::{Closed, Merge, MergeEffect, Outlet, Receiver, Sender, mailbox};
use lavashell_core::platform::PlatformFacts;

struct ReplacedFacts(PlatformFacts);

impl Merge for ReplacedFacts {
    type Key = ();

    fn effect(&self) -> MergeEffect<()> {
        MergeEffect::Overwrites(())
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, thiserror::Error)]
pub enum Error {
    #[error("the platform facts were not sent, because the views that read them have ended")]
    SendFacts(#[source] Closed),
}

#[derive(Clone)]
pub struct FactsSender(Sender<ReplacedFacts>);

impl FactsSender {
    pub fn send(&self, facts: PlatformFacts) -> Result<(), Error> {
        self.0
            .deliver(ReplacedFacts(facts))
            .map_err(Error::SendFacts)
    }
}

pub(crate) struct FactsInbox {
    sender: FactsSender,
    arrived: Receiver<ReplacedFacts>,
}

impl Default for FactsInbox {
    fn default() -> Self {
        let (sender, arrived) = mailbox();
        Self {
            sender: FactsSender(sender),
            arrived,
        }
    }
}

impl FactsInbox {
    pub(crate) fn sender(&self) -> FactsSender {
        self.sender.clone()
    }

    pub(crate) fn wake_on_arrival(&self, wake: Outlet<()>) {
        self.arrived.on_arrival(move || {
            let _the_views_drop_this_inbox_before_their_own_inbox_closes = wake.push(());
        });
    }

    pub(crate) fn take_latest(&self) -> Option<PlatformFacts> {
        let arrived = self.arrived.take_arrived().unwrap_or_default();
        arrived.into_iter().last().map(|ReplacedFacts(facts)| facts)
    }
}

#[cfg(test)]
mod tests;
