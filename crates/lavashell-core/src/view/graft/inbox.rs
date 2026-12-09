// SPDX-License-Identifier: GPL-3.0-only
use super::{BubbleTicket, GraftInput, InputOutcome};
use crate::view::{InputEvent, View};
use std::cell::RefCell;

#[derive(Debug)]
pub enum GraftDelivery {
    Forwarded(InputEvent),
    Offered(InputEvent, BubbleTicket),
}

#[derive(Debug, Default)]
pub struct GraftInbox(RefCell<Mailbox>);

#[derive(Debug)]
enum Mailbox {
    Open(Vec<GraftDelivery>),
    Closed,
}

impl Default for Mailbox {
    fn default() -> Self {
        Self::Open(Vec::new())
    }
}

impl GraftInbox {
    #[must_use]
    pub fn take(&self) -> Vec<GraftDelivery> {
        match &mut *self.0.borrow_mut() {
            Mailbox::Open(deliveries) => std::mem::take(deliveries),
            Mailbox::Closed => Vec::new(),
        }
    }

    #[must_use]
    pub fn is_empty(&self) -> bool {
        match &*self.0.borrow() {
            Mailbox::Open(deliveries) => deliveries.is_empty(),
            Mailbox::Closed => true,
        }
    }

    pub fn close(&self) {
        *self.0.borrow_mut() = Mailbox::Closed;
    }

    fn put(&self, delivery: GraftDelivery) {
        if let Mailbox::Open(deliveries) = &mut *self.0.borrow_mut() {
            deliveries.push(delivery);
        }
    }
}

impl GraftInput for GraftInbox {
    fn forward(&self, event: InputEvent) {
        self.put(GraftDelivery::Forwarded(event));
    }

    fn offer(&self, event: InputEvent, ticket: BubbleTicket) {
        self.put(GraftDelivery::Offered(event, ticket));
    }
}

impl InputOutcome {
    #[must_use]
    pub fn bubbling(self) -> Option<BubbleTicket> {
        match self {
            Self::Unhandled(ticket) => ticket,
            Self::Handled | Self::Forwarded => None,
        }
    }
}

impl View {
    pub fn receive(&mut self, delivery: GraftDelivery) -> Option<BubbleTicket> {
        match delivery {
            GraftDelivery::Forwarded(event) => {
                self.input(event);
                None
            }
            GraftDelivery::Offered(event, ticket) => self.offer_input(event, ticket).bubbling(),
        }
    }
}
