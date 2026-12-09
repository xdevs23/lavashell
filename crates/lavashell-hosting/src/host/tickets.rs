// SPDX-License-Identifier: GPL-3.0-only
use super::GuestDetached;
use lavashell_core::view::BubbleTicket;
use lavashell_core::view::InputAnswer;
use lavashell_hosting_protocol::{InputSequence, InputVerdict};
use lavashell_ids::IdCounter;
use std::collections::BTreeMap;
use std::mem;

#[derive(Default)]
pub(super) struct InputTickets {
    sequences: IdCounter,
    pending: BTreeMap<InputSequence, Option<BubbleTicket>>,
}

impl InputTickets {
    pub(super) fn forward(&mut self) -> Result<InputSequence, GuestDetached> {
        let sequence = InputSequence(
            (self.sequences.next_id()).map_err(GuestDetached::InputSequencesExhausted)?,
        );
        self.pending.extend([(sequence, None)]);
        Ok(sequence)
    }

    pub(super) fn offer(&mut self, ticket: BubbleTicket) -> Result<InputSequence, GuestDetached> {
        let sequence = InputSequence(
            (self.sequences.next_id()).map_err(GuestDetached::InputSequencesExhausted)?,
        );
        self.pending.extend([(sequence, Some(ticket))]);
        Ok(sequence)
    }

    pub(super) fn settle(
        &mut self,
        verdict: InputVerdict,
    ) -> Result<Option<BubbleTicket>, GuestDetached> {
        let Some(ticket) = self.pending.remove(&verdict.sequence) else {
            return Err(GuestDetached::UnsentInput(verdict.sequence));
        };
        Ok(match verdict.outcome {
            InputAnswer::Handled => None,
            InputAnswer::Unhandled => ticket,
        })
    }

    pub(super) fn take_unsettled(&mut self) -> impl Iterator<Item = BubbleTicket> {
        mem::take(&mut self.pending).into_values().flatten()
    }
}
