// SPDX-License-Identifier: GPL-3.0-only
use crate::text_input::{AnchoredSelection, ComposingText, EditedText, ImeEdit, InitialText};
use lavashell_core::input_method::utf16::{
    PartialCharacter, Utf16Selection, backward, backward_code_points, byte_at, clamped_byte_at,
    forward, forward_code_points,
};
use lavashell_core::input_method::{
    ExpectedText, FieldText, Preedit, SurroundingText, TextCommand,
};
use std::iter;
use std::ops::Range;

#[derive(Default)]
pub(super) struct MirroredEdit {
    pub(super) commands: Vec<TextCommand>,
    pub(super) shown: Vec<ExpectedText>,
}

impl MirroredEdit {
    fn command(&mut self, command: TextCommand, shown: ExpectedText) {
        self.commands.push(command);
        self.shown.push(shown);
    }

    fn command_with_unknown_outcome(&mut self, command: TextCommand) {
        self.commands.push(command);
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum SeenText {
    Same,
    SelectionMoved,
    Changed,
}

pub(super) enum FieldMirror {
    Known(KnownField),
    Opaque(OpaqueField),
}

impl FieldMirror {
    pub(super) fn of(text: &FieldText) -> Self {
        match text {
            FieldText::Surrounding(surrounding) => Self::Known(KnownField::of(surrounding)),
            FieldText::Protected | FieldText::Unknown => Self::Opaque(OpaqueField::default()),
        }
    }

    pub(super) fn apply(&mut self, edit: ImeEdit) -> MirroredEdit {
        let mut mirrored = MirroredEdit::default();
        match self {
            Self::Known(known) => known.apply(edit, &mut mirrored),
            Self::Opaque(opaque) => opaque.apply(edit, &mut mirrored),
        }
        mirrored
    }

    pub(super) fn app_state(&self) -> Option<ExpectedText> {
        match self {
            Self::Known(known) => Some(known.app_state()),
            Self::Opaque(_) => None,
        }
    }

    pub(super) fn is_composing(&self) -> bool {
        match self {
            Self::Known(known) => known.composing.is_some(),
            Self::Opaque(opaque) => opaque.composing.is_some(),
        }
    }

    pub(super) fn see(&mut self, seen: &FieldText) -> SeenText {
        match (self, seen) {
            (Self::Known(known), FieldText::Surrounding(surrounding)) => known.see(surrounding),
            (Self::Opaque(_), FieldText::Protected | FieldText::Unknown) => SeenText::Same,
            (Self::Known(_), FieldText::Protected | FieldText::Unknown)
            | (Self::Opaque(_), FieldText::Surrounding(_)) => SeenText::Changed,
        }
    }

    pub(super) fn edited_text(&self) -> Option<EditedText> {
        match self {
            Self::Known(known) => EditedText::of(
                known.text.clone(),
                known.anchor,
                known.cursor,
                known.composing.as_ref(),
            ),
            Self::Opaque(_) => None,
        }
    }

    pub(super) fn initial_text(&self) -> Option<InitialText> {
        match self {
            Self::Known(known) => Some(InitialText {
                utf16_selection: known.utf16_selection()?.selection,
                text: known.text.clone(),
            }),
            Self::Opaque(_) => None,
        }
    }

    pub(super) fn reported_selection(&self) -> Option<Utf16Selection> {
        match self {
            Self::Known(known) => known.utf16_selection(),
            Self::Opaque(_) => None,
        }
    }

    pub(super) fn anchored_selection(&self) -> Option<AnchoredSelection> {
        match self {
            Self::Known(known) => known.anchored_selection(),
            Self::Opaque(_) => None,
        }
    }
}

pub(super) struct KnownField {
    text: String,
    cursor: usize,
    anchor: usize,
    composing: Option<Range<usize>>,
}

impl KnownField {
    fn of(surrounding: &SurroundingText) -> Self {
        Self {
            text: surrounding.text().to_owned(),
            cursor: surrounding.cursor(),
            anchor: surrounding.anchor(),
            composing: None,
        }
    }

    fn apply(&mut self, edit: ImeEdit, mirrored: &mut MirroredEdit) {
        match edit {
            ImeEdit::CommitText { text, new_cursor } => self.commit(text, new_cursor, mirrored),
            ImeEdit::SetComposingText { text, new_cursor } => {
                self.compose(&text, new_cursor, mirrored);
            }
            ImeEdit::SetComposingRegion(region) => self.mark_composing(&region, mirrored),
            ImeEdit::FinishComposingText => self.finish_composing(mirrored),
            ImeEdit::DeleteSurrounding { before, after } => {
                let span = self.edited_span();
                let start = backward(&self.text, span.start, before, PartialCharacter::Covered);
                let end = forward(&self.text, span.end, after, PartialCharacter::Covered);
                self.delete_around(span, start..end, mirrored);
            }
            ImeEdit::DeleteSurroundingInCodePoints { before, after } => {
                let span = self.edited_span();
                let start = backward_code_points(&self.text, span.start, before);
                let end = forward_code_points(&self.text, span.end, after);
                self.delete_around(span, start..end, mirrored);
            }
            ImeEdit::SetSelection(selection) => self.select(&selection, mirrored),
            ImeEdit::PerformEditorAction(action) => {
                mirrored.command_with_unknown_outcome(TextCommand::Action(action));
            }
            ImeEdit::BeginBatchEdit | ImeEdit::EndBatchEdit | ImeEdit::RequestCursorUpdates(_) => {}
        }
    }

    fn selection(&self) -> Range<usize> {
        self.cursor.min(self.anchor)..self.cursor.max(self.anchor)
    }

    fn edited_span(&self) -> Range<usize> {
        let selection = self.selection();
        match &self.composing {
            Some(region) => selection.start.min(region.start)..selection.end.max(region.end),
            None => selection,
        }
    }

    fn replaced_span(&self) -> Range<usize> {
        self.composing.clone().unwrap_or_else(|| self.selection())
    }

    fn collapse_at(&mut self, at: usize) {
        self.cursor = at;
        self.anchor = at;
    }

    fn app_state(&self) -> ExpectedText {
        match &self.composing {
            Some(region) => {
                let mut text = self.text.clone();
                text.replace_range(region.clone(), "");
                ExpectedText {
                    text,
                    cursor: region.start,
                    anchor: region.start,
                }
            }
            None => ExpectedText {
                text: self.text.clone(),
                cursor: self.cursor,
                anchor: self.anchor,
            },
        }
    }

    fn see(&mut self, seen: &SurroundingText) -> SeenText {
        let state = self.app_state();
        if state.shows(seen) {
            SeenText::Same
        } else if self.composing.is_none() && state.text == seen.text() {
            self.cursor = seen.cursor();
            self.anchor = seen.anchor();
            SeenText::SelectionMoved
        } else {
            SeenText::Changed
        }
    }

    fn commit(&mut self, text: String, new_cursor: i32, mirrored: &mut MirroredEdit) {
        let replaced = self.replaced_span();
        self.composing = None;
        let inserted = self.insert(replaced, &text);
        let at = self.position_after(&inserted, new_cursor);
        self.collapse_at(at);
        let committed = ExpectedText::collapsed(self.text.clone(), inserted.end);
        mirrored.command(TextCommand::Commit(text), committed.clone());
        mirrored.command(TextCommand::SetPreedit(None), committed);
        self.restore_selection(inserted.end, mirrored);
    }

    fn compose(&mut self, text: &str, new_cursor: i32, mirrored: &mut MirroredEdit) {
        let replaced = self.replaced_span();
        let was_composing = self.composing.take().is_some();
        let inserted = self.insert(replaced.clone(), text);
        let at = self.position_after(&inserted, new_cursor);
        self.collapse_at(at);
        if inserted.is_empty() {
            let emptied = ExpectedText::collapsed(self.text.clone(), inserted.start);
            if was_composing {
                mirrored.command(TextCommand::SetPreedit(None), emptied);
            } else if !replaced.is_empty() {
                mirrored.command(TextCommand::Commit(String::new()), emptied);
            }
            self.restore_selection(inserted.start, mirrored);
        } else {
            let preedit = self.preedit_of(&inserted);
            self.composing = Some(inserted);
            mirrored.command(TextCommand::SetPreedit(preedit), self.app_state());
        }
    }

    fn mark_composing(&mut self, region: &Range<u32>, mirrored: &mut MirroredEdit) {
        let start = clamped_byte_at(&self.text, region.start);
        let end = clamped_byte_at(&self.text, region.end);
        let marked = start.min(end)..start.max(end);
        if self.composing.as_ref() == Some(&marked) {
            return;
        }
        if marked.is_empty() {
            self.finish_composing(mirrored);
            return;
        }
        let app_selection = (self.end_composing(mirrored))
            .map_or_else(|| self.selection(), |app_cursor| app_cursor..app_cursor);
        if app_selection != marked {
            self.select_in_app(marked.clone(), mirrored);
        }
        let preedit = self.preedit_of(&marked);
        self.composing = Some(marked);
        mirrored.command(TextCommand::SetPreedit(preedit), self.app_state());
    }

    fn finish_composing(&mut self, mirrored: &mut MirroredEdit) {
        if let Some(app_cursor) = self.end_composing(mirrored) {
            self.restore_selection(app_cursor, mirrored);
        }
    }

    fn end_composing(&mut self, mirrored: &mut MirroredEdit) -> Option<usize> {
        let region = self.composing.take()?;
        let committed = ExpectedText::collapsed(self.text.clone(), region.end);
        let composed = self.text[region.clone()].to_owned();
        mirrored.command(TextCommand::Commit(composed), committed.clone());
        mirrored.command(TextCommand::SetPreedit(None), committed);
        Some(region.end)
    }

    fn delete_around(
        &mut self,
        span: Range<usize>,
        deleted: Range<usize>,
        mirrored: &mut MirroredEdit,
    ) {
        if deleted == span {
            return;
        }
        let composing = self.composing.clone();
        if self.end_composing(mirrored).is_some() {
            self.select_in_app(span.clone(), mirrored);
        }
        self.text.replace_range(span.end..deleted.end, "");
        self.text.replace_range(deleted.start..span.start, "");
        let removed = span.start - deleted.start;
        self.cursor -= removed;
        self.anchor -= removed;
        let after_deletion = match composing {
            Some(_) => ExpectedText {
                text: self.text.clone(),
                cursor: span.end - removed,
                anchor: span.start - removed,
            },
            None => self.app_state(),
        };
        let deletion = TextCommand::DeleteSurrounding {
            before: removed,
            after: deleted.end - span.end,
        };
        mirrored.command(deletion, after_deletion);
        if let Some(region) = composing {
            let region = region.start - removed..region.end - removed;
            self.select_in_app(region.clone(), mirrored);
            let preedit = self.preedit_of(&region);
            self.composing = Some(region);
            mirrored.command(TextCommand::SetPreedit(preedit), self.app_state());
        }
    }

    fn select(&mut self, selection: &Range<u32>, mirrored: &mut MirroredEdit) {
        let (Some(anchor), Some(cursor)) = (
            byte_at(&self.text, selection.start),
            byte_at(&self.text, selection.end),
        ) else {
            return;
        };
        if (cursor, anchor) == (self.cursor, self.anchor) {
            return;
        }
        let shown_before = self
            .composing
            .clone()
            .map(|region| self.preedit_of(&region));
        self.cursor = cursor;
        self.anchor = anchor;
        match self.composing.clone() {
            Some(region) => {
                let shown = self.preedit_of(&region);
                if shown_before != Some(shown.clone()) {
                    mirrored.command(TextCommand::SetPreedit(shown), self.app_state());
                }
            }
            None => mirrored.command(
                TextCommand::SetSelection { cursor, anchor },
                self.app_state(),
            ),
        }
    }

    fn insert(&mut self, replaced: Range<usize>, text: &str) -> Range<usize> {
        let start = replaced.start;
        self.text.replace_range(replaced, text);
        start..start + text.len()
    }

    fn position_after(&self, inserted: &Range<usize>, new_cursor: i32) -> usize {
        if new_cursor > 0 {
            let past_the_end = new_cursor.unsigned_abs() - 1;
            forward(
                &self.text,
                inserted.end,
                past_the_end,
                PartialCharacter::Covered,
            )
        } else {
            let before = new_cursor.unsigned_abs();
            backward(
                &self.text,
                inserted.start,
                before,
                PartialCharacter::Covered,
            )
        }
    }

    fn restore_selection(&self, app_cursor: usize, mirrored: &mut MirroredEdit) {
        if (self.cursor, self.anchor) != (app_cursor, app_cursor) {
            let selection = TextCommand::SetSelection {
                cursor: self.cursor,
                anchor: self.anchor,
            };
            mirrored.command(selection, self.app_state());
        }
    }

    fn select_in_app(&self, span: Range<usize>, mirrored: &mut MirroredEdit) {
        let selection = TextCommand::SetSelection {
            cursor: span.end,
            anchor: span.start,
        };
        let selected = ExpectedText {
            text: self.text.clone(),
            cursor: span.end,
            anchor: span.start,
        };
        mirrored.command(selection, selected);
    }

    fn preedit_of(&self, region: &Range<usize>) -> Option<Preedit> {
        let inside = region.start..=region.end;
        let selection = self.selection();
        let cursor = (inside.contains(&selection.start) && inside.contains(&selection.end))
            .then(|| selection.start - region.start..selection.end - region.start);
        preedit(self.text[region.clone()].to_owned(), cursor)
    }

    fn utf16_selection(&self) -> Option<Utf16Selection> {
        Utf16Selection::of(
            &self.text,
            self.anchor,
            self.cursor,
            self.composing.as_ref(),
        )
    }

    fn anchored_selection(&self) -> Option<AnchoredSelection> {
        let Utf16Selection {
            selection,
            composing,
        } = self.utf16_selection()?;
        let composing = (self.composing.as_ref())
            .zip(composing)
            .map(|(region, units)| ComposingText {
                start: units.start,
                text: self.text[region.clone()].to_owned(),
            });
        Some(AnchoredSelection {
            selection,
            composing,
        })
    }
}

#[derive(Default)]
pub(super) struct OpaqueField {
    composing: Option<String>,
    entered: String,
}

impl OpaqueField {
    fn apply(&mut self, edit: ImeEdit, mirrored: &mut MirroredEdit) {
        match edit {
            ImeEdit::CommitText { text, .. } => {
                self.composing = None;
                self.entered.push_str(&text);
                mirrored.command_with_unknown_outcome(TextCommand::Commit(text));
                mirrored.command_with_unknown_outcome(TextCommand::SetPreedit(None));
            }
            ImeEdit::SetComposingText { text, new_cursor } => {
                let preedit = composed_preedit(&text, new_cursor);
                let was_composing = self.composing.take().is_some();
                if preedit.is_some() || was_composing {
                    mirrored.command_with_unknown_outcome(TextCommand::SetPreedit(preedit));
                }
                self.composing = (!text.is_empty()).then_some(text);
            }
            ImeEdit::SetComposingRegion(_) | ImeEdit::FinishComposingText => {
                if let Some(composed) = self.composing.take() {
                    self.entered.push_str(&composed);
                    mirrored.command_with_unknown_outcome(TextCommand::Commit(composed));
                    mirrored.command_with_unknown_outcome(TextCommand::SetPreedit(None));
                }
            }
            ImeEdit::DeleteSurrounding { before, after } => {
                let end = self.entered.len();
                let start = backward(&self.entered, end, before, PartialCharacter::Covered);
                self.delete_entered(start, after, mirrored);
            }
            ImeEdit::DeleteSurroundingInCodePoints { before, after } => {
                let start = backward_code_points(&self.entered, self.entered.len(), before);
                self.delete_entered(start, after, mirrored);
            }
            ImeEdit::PerformEditorAction(action) => {
                mirrored.command_with_unknown_outcome(TextCommand::Action(action));
            }
            ImeEdit::SetSelection(_)
            | ImeEdit::BeginBatchEdit
            | ImeEdit::EndBatchEdit
            | ImeEdit::RequestCursorUpdates(_) => {}
        }
    }
}

impl OpaqueField {
    fn delete_entered(&mut self, start: usize, after: u32, mirrored: &mut MirroredEdit) {
        let deleted = self.entered[start..].chars().count();
        self.entered.truncate(start);
        iter::repeat_n(TextCommand::DeleteBackward, deleted)
            .for_each(|deletion| mirrored.command_with_unknown_outcome(deletion));
        if after > 0 {
            log::debug!(
                "the input method asked to delete text after the cursor of a field whose text the \
                 host cannot read, so the host deletes nothing after the cursor"
            );
        }
    }
}

fn composed_preedit(text: &str, new_cursor: i32) -> Option<Preedit> {
    if text.is_empty() {
        return None;
    }
    let at = if new_cursor > 0 { text.len() } else { 0 };
    preedit(text.to_owned(), Some(at..at))
}

fn preedit(text: String, cursor: Option<Range<usize>>) -> Option<Preedit> {
    match Preedit::new(text, cursor) {
        Ok(preedit) => Some(preedit),
        Err(refusal) => {
            log::warn!(
                "the composing text sent by the input method is not a valid preedit: {refusal}"
            );
            None
        }
    }
}

#[cfg(test)]
mod tests;
