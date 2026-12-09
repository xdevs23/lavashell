// SPDX-License-Identifier: GPL-3.0-only
use super::{BubbleTicket, InputAnswer, InputOutcome};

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
    pub fn holding(ticket: BubbleTicket) -> Self {
        Self {
            ticket: Some(ticket),
            unhandled: false,
        }
    }

    pub fn answering() -> Self {
        Self {
            ticket: None,
            unhandled: false,
        }
    }

    pub fn answer(&self) -> InputAnswer {
        if self.unhandled {
            InputAnswer::Unhandled
        } else {
            InputAnswer::Handled
        }
    }

    pub fn outcome(self) -> InputOutcome {
        let answer = self.answer();
        match (self.ticket, answer) {
            (Some(ticket), InputAnswer::Unhandled) => InputOutcome::Unhandled(Some(ticket)),
            (Some(_), InputAnswer::Handled) => InputOutcome::Handled,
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
