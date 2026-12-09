// SPDX-License-Identifier: GPL-3.0-only
use super::{BubbleTicket, InputOutcome};

pub(in crate::view) trait Reply {
    fn leave_unhandled(&mut self);

    fn carry_host_ticket(&mut self) -> Option<Box<BubbleTicket>>;
}

pub(in crate::view) struct FromWindow;

pub(in crate::view) struct ToHost {
    ticket: Option<BubbleTicket>,
    unhandled: bool,
}

impl Reply for FromWindow {
    fn leave_unhandled(&mut self) {}

    fn carry_host_ticket(&mut self) -> Option<Box<BubbleTicket>> {
        None
    }
}

impl ToHost {
    pub fn new(ticket: BubbleTicket) -> Self {
        Self {
            ticket: Some(ticket),
            unhandled: false,
        }
    }

    pub fn outcome(self) -> InputOutcome {
        match (self.ticket, self.unhandled) {
            (Some(ticket), true) => InputOutcome::Unhandled(Some(ticket)),
            (Some(_), false) => InputOutcome::Handled,
            (None, _) => InputOutcome::Forwarded,
        }
    }
}

impl Reply for ToHost {
    fn leave_unhandled(&mut self) {
        self.unhandled = true;
    }

    fn carry_host_ticket(&mut self) -> Option<Box<BubbleTicket>> {
        self.ticket.take().map(Box::new)
    }
}
