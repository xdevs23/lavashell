// SPDX-License-Identifier: GPL-3.0-only
use super::SurfaceRecords;
use crate::hosted_views::{SourcedSession, TicketEnd};
use lavashell_core::scene::tree::NamespaceId;
use lavashell_core::surface::SurfaceId;
use lavashell_core::view::{Cursor, ForeignBubbleTicket, InputOutcome, ViewKey};
use std::collections::{BTreeSet, HashMap};

impl SurfaceRecords {
    pub(crate) fn deliver_to_guests(&mut self) {
        let hosted = self.hosted.clone();
        hosted.deliver(|surface, ticket| {
            let Some(view) = self.open_view_mut(surface) else {
                return TicketEnd::HostGone;
            };
            match view.bubble_unhandled(ticket).map(InputOutcome::bubbling) {
                Ok(None) => TicketEnd::Settled,
                Ok(Some(_)) | Err(ForeignBubbleTicket) => TicketEnd::Foreign,
            }
        });
    }

    pub(crate) fn text_sessions(
        &self,
    ) -> impl Iterator<Item = (SurfaceId, Option<SourcedSession>)> + '_ {
        (self.open_records())
            .map(|(surface, record)| (surface, self.hosted.text_session(&record.view)))
    }

    pub(crate) fn cursor(&self, surface: SurfaceId) -> Option<Cursor> {
        Some(self.hosted.cursor(self.open_view(surface)?))
    }

    pub(crate) fn grafted_within(&self, surface: SurfaceId) -> Option<BTreeSet<NamespaceId>> {
        Some(self.hosted.grafted_within(self.open_view(surface)?))
    }

    pub(crate) fn release_ungrafted_guests(&self) {
        let guests = self.hosted.live();
        if guests.is_empty() {
            return;
        }
        let guest_views = (guests.iter()).filter_map(|guest| Some(guest.view()?.borrow()));
        let mut grafting: HashMap<ViewKey, BTreeSet<NamespaceId>> = (self.open_records())
            .map(|(_, record)| (record.view.key().clone(), record.view.grafts().collect()))
            .collect();
        grafting.extend(guest_views.map(|view| (view.key().clone(), view.grafts().collect())));
        self.hosted.release_ungrafted(&grafting);
    }
}
