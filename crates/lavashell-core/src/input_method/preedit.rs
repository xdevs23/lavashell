// SPDX-License-Identifier: GPL-3.0-only
use std::ops::Range;

#[derive(Clone, Debug, PartialEq, Eq)]
#[cfg_attr(
    feature = "serde",
    derive(serde::Serialize, serde::Deserialize),
    serde(try_from = "PreeditParts")
)]
pub struct Preedit {
    text: String,
    cursor: Option<Range<usize>>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, thiserror::Error)]
pub enum PreeditError {
    #[error("a preedit must have text")]
    Empty,
    #[error(
        "the cursor of a preedit must start before its end on character boundaries of its text"
    )]
    Cursor,
}

impl Preedit {
    pub fn new(text: String, cursor: Option<Range<usize>>) -> Result<Self, PreeditError> {
        if text.is_empty() {
            return Err(PreeditError::Empty);
        }
        let on_boundaries = |range: &Range<usize>| {
            range.start <= range.end
                && text.is_char_boundary(range.start)
                && text.is_char_boundary(range.end)
        };
        if cursor.as_ref().is_some_and(|range| !on_boundaries(range)) {
            return Err(PreeditError::Cursor);
        }
        Ok(Self { text, cursor })
    }

    #[must_use]
    pub fn text(&self) -> &str {
        &self.text
    }

    #[must_use]
    pub fn cursor(&self) -> Option<Range<usize>> {
        self.cursor.clone()
    }
}

#[cfg(feature = "serde")]
#[derive(serde::Deserialize)]
#[serde(rename = "Preedit")]
struct PreeditParts {
    text: String,
    cursor: Option<Range<usize>>,
}

#[cfg(feature = "serde")]
impl TryFrom<PreeditParts> for Preedit {
    type Error = PreeditError;

    fn try_from(PreeditParts { text, cursor }: PreeditParts) -> Result<Self, PreeditError> {
        Self::new(text, cursor)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_preedit_needs_text_and_a_cursor_on_character_boundaries_of_it() {
        assert_eq!(Preedit::new(String::new(), None), Err(PreeditError::Empty));
        let cursor = |range| Preedit::new("a雪".to_owned(), Some(range)).map(|p| p.cursor());
        assert_eq!(cursor(1..4), Ok(Some(1..4)));
        assert_eq!(cursor(0..0), Ok(Some(0..0)));
        assert_eq!(cursor(1..2), Err(PreeditError::Cursor));
        assert_eq!(cursor(4..5), Err(PreeditError::Cursor));
        assert_eq!(
            cursor(Range { start: 4, end: 1 }),
            Err(PreeditError::Cursor)
        );
        let hidden = Preedit::new("a雪".to_owned(), None).map(|p| p.cursor());
        assert_eq!(hidden, Ok(None));
    }

    #[cfg(feature = "serde")]
    #[test]
    fn a_read_preedit_passes_the_same_checks() -> crate::test_error::TestResult {
        let preedit = Preedit::new("a雪".to_owned(), Some(1..4))?;
        let bytes = postcard::to_allocvec(&preedit)?;
        assert_eq!(postcard::from_bytes::<Preedit>(&bytes)?, preedit);
        let empty = postcard::to_allocvec(&("", None::<Range<usize>>))?;
        assert!(postcard::from_bytes::<Preedit>(&empty).is_err());
        let inside = postcard::to_allocvec(&("a雪", Some(1_usize..2_usize)))?;
        assert!(postcard::from_bytes::<Preedit>(&inside).is_err());
        Ok(())
    }
}
