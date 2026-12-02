// SPDX-License-Identifier: GPL-3.0-only
use crate::sctk;
use lavashell_core::input_method::{Preedit, TextCommand};
use sctk::reexports::protocols::wp::text_input::zv3::client::zwp_text_input_v3::Event;

#[derive(Default)]
pub(super) struct PendingChanges {
    deleted: Option<(usize, usize)>,
    committed: Option<String>,
    preedit: Option<Preedit>,
}

impl PendingChanges {
    pub fn change(&mut self, event: Event) {
        match event {
            Event::PreeditString {
                text,
                cursor_begin,
                cursor_end,
            } => {
                self.preedit = (text.filter(|text| !text.is_empty()))
                    .and_then(|text| preedit(text, cursor_begin, cursor_end));
            }
            Event::CommitString { text } => {
                self.committed = text.filter(|text| !text.is_empty());
            }
            Event::DeleteSurroundingText {
                before_length,
                after_length,
            } => {
                self.deleted = usize::try_from(before_length)
                    .ok()
                    .zip(usize::try_from(after_length).ok())
                    .filter(|&lengths| lengths != (0, 0));
            }
            _ => {}
        }
    }

    pub fn edits_text(&self) -> bool {
        self.deleted.is_some() || self.committed.is_some()
    }

    pub fn commands(self) -> Vec<TextCommand> {
        let deleted =
            (self.deleted).map(|(before, after)| TextCommand::DeleteSurrounding { before, after });
        let committed = self.committed.map(TextCommand::Commit);
        (deleted.into_iter())
            .chain(committed)
            .chain([TextCommand::SetPreedit(self.preedit)])
            .collect()
    }
}

fn preedit(text: String, cursor_begin: i32, cursor_end: i32) -> Option<Preedit> {
    if (cursor_begin, cursor_end) != (-1, -1) {
        match (usize::try_from(cursor_begin), usize::try_from(cursor_end)) {
            (Ok(begin), Ok(end)) => match Preedit::new(text.clone(), Some(begin..end)) {
                Ok(preedit) => return Some(preedit),
                Err(refusal) => log::debug!(
                    "the input method placed the preedit cursor where it cannot be: {refusal}"
                ),
            },
            (Err(negative), _) | (_, Err(negative)) => {
                log::debug!(
                    "the input method placed the preedit cursor before its text: {negative}"
                );
            }
        }
    }
    Preedit::new(text, None).ok()
}
