// SPDX-License-Identifier: GPL-3.0-only
use lavashell_core::input_method::TextSession;
use lavashell_core::surface::SurfaceId;
use lavashell_platform::TextInputRequest;
use std::collections::BTreeMap;

#[derive(Default)]
pub(crate) struct PublishedTextSessions(BTreeMap<SurfaceId, TextSession>);

impl PublishedTextSessions {
    pub fn changes(
        &mut self,
        current: impl IntoIterator<Item = (SurfaceId, Option<TextSession>)>,
    ) -> Vec<TextInputRequest> {
        let current: BTreeMap<_, _> = current.into_iter().collect();
        self.0.retain(|surface, _| current.contains_key(surface));
        let mut changes = Vec::new();
        for (surface, session) in current {
            if self.0.get(&surface) == session.as_ref() {
                continue;
            }
            let _replaced_session = match &session {
                Some(session) => self.0.insert(surface, session.clone()),
                None => self.0.remove(&surface),
            };
            changes.push(TextInputRequest { surface, session });
        }
        changes
    }
}

#[cfg(test)]
mod tests;
