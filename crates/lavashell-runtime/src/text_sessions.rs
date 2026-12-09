// SPDX-License-Identifier: GPL-3.0-only
use crate::hosted_views::SourcedSession;
use lavashell_core::input_method::{SessionId, TextSession};
use lavashell_core::surface::SurfaceId;
use lavashell_core::view::ViewKey;
use lavashell_platform::TextInputRequest;
use std::collections::BTreeMap;

#[derive(Default)]
pub(crate) struct PublishedTextSessions {
    published: BTreeMap<SurfaceId, Published>,
    last_id: SessionId,
}

struct Published {
    source: ViewKey,
    source_id: SessionId,
    session: TextSession,
}

impl PublishedTextSessions {
    pub fn changes(
        &mut self,
        current: impl IntoIterator<Item = (SurfaceId, Option<SourcedSession>)>,
    ) -> Vec<TextInputRequest> {
        let current: BTreeMap<_, _> = current.into_iter().collect();
        self.published
            .retain(|surface, _| current.contains_key(surface));
        let mut changes = Vec::new();
        for (surface, sourced) in current {
            let earlier = self.published.remove(&surface);
            let published = sourced.map(|sourced| self.renumber(earlier.as_ref(), sourced));
            let session = published
                .as_ref()
                .map(|published| published.session.clone());
            if earlier.map(|earlier| earlier.session) != session {
                changes.push(TextInputRequest { surface, session });
            }
            self.published
                .extend(published.map(|published| (surface, published)));
        }
        changes
    }

    fn renumber(&mut self, earlier: Option<&Published>, sourced: SourcedSession) -> Published {
        let SourcedSession {
            source,
            mut session,
        } = sourced;
        let source_id = session.id;
        let continued = earlier
            .filter(|earlier| earlier.source == source && earlier.source_id == source_id)
            .map(|earlier| earlier.session.id);
        session.id = continued.unwrap_or_else(|| {
            self.last_id = self.last_id.next();
            self.last_id
        });
        Published {
            source,
            source_id,
            session,
        }
    }
}

#[cfg(test)]
mod tests;
