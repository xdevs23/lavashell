// SPDX-License-Identifier: GPL-3.0-only
use crate::input_method::Preedit;
use crate::ui::NodeId;
use std::ops::Range;

#[derive(PartialEq)]
pub(super) struct FieldPreedit {
    pub field: NodeId,
    pub preedit: Preedit,
}

pub(super) struct Composition {
    pub text: String,
    pub preedit: Range<usize>,
    pub cursor: Option<Range<usize>>,
}

impl Composition {
    pub fn of(value: &str, cursor: usize, preedit: &Preedit) -> Self {
        let text = [&value[..cursor], preedit.text(), &value[cursor..]].concat();
        let placed = |range: Range<usize>| cursor + range.start..cursor + range.end;
        Self {
            text,
            preedit: cursor..cursor + preedit.text().len(),
            cursor: preedit.cursor().map(placed),
        }
    }

    pub fn caret_index(&self) -> usize {
        self.cursor
            .as_ref()
            .map_or(self.preedit.end, |cursor| cursor.end)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::input_method::PreeditError;

    #[test]
    fn a_preedit_is_inserted_at_the_cursor_with_its_own_cursor_inside_it()
    -> Result<(), PreeditError> {
        let preedit = Preedit::new("雪な".to_owned(), Some(3..6))?;
        let composition = Composition::of("acd", 1, &preedit);
        assert_eq!(composition.text, "a雪なcd");
        assert_eq!(composition.preedit, 1..7);
        assert_eq!(composition.cursor, Some(4..7));
        assert_eq!(composition.caret_index(), 7);
        let hidden = Composition::of("ab", 2, &Preedit::new("x".to_owned(), None)?);
        assert_eq!(
            (hidden.text.as_str(), hidden.cursor.as_ref()),
            ("abx", None)
        );
        assert_eq!(hidden.caret_index(), 3);
        Ok(())
    }
}
