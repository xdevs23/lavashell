// SPDX-License-Identifier: GPL-3.0-only
use icu_locale_core::LanguageIdentifier;
use icu_normalizer::ComposingNormalizerBorrowed;
use lavashell_keyboard_layout::{Key, Output, Page, Typed};
use thiserror::Error;

use super::Problem;
use super::spec::{
    Face, MoreKeyEntry, Output as SpecOutput, more_key_pieces, parse_hint_label, parse_key_spec,
    parse_more_key,
};
use super::styles::KeyAttributes;
use super::texts::Texts;
use super::vocabulary::{Code, KeyCasing};
use crate::abbreviations::Abbreviations;
use crate::casing::titlecased;

const ADDITIONAL_MORE_KEYS_MARKER: &str = "%";

#[derive(Debug, Error)]
pub enum KeyError {
    #[error("a key does not have a keySpec")]
    NoSpec,
    #[error("a key showing the icon {0} does not type a text")]
    IconWithoutText(String),
    #[error(
        "the icon {icon} stands for {text:?}, which lacks an abbreviation among the Unicode name aliases"
    )]
    IconWithoutAbbreviation { icon: String, text: String },
    #[error("the key code {0} stands among the more keys of a typed key")]
    CodeAmongMoreKeys(String),
}

pub struct KeyReader<'a> {
    pub page: Page,
    pub upcase_for: Option<&'a LanguageIdentifier>,
    pub texts: &'a Texts<'a>,
    pub abbreviations: &'a Abbreviations,
}

impl KeyReader<'_> {
    pub fn key(&self, read: &KeyAttributes) -> Result<Key, Problem> {
        let spec = read.spec.as_deref().ok_or(KeyError::NoSpec)?;
        let spec = parse_key_spec(&self.texts.resolve(spec)?)?;
        let upcase = self
            .upcase_for
            .filter(|_| read.casing == KeyCasing::FollowsShift);
        let written = |text: String| {
            let cased = match upcase {
                Some(locale) => titlecased(&text, locale),
                None => text,
            };
            ComposingNormalizerBorrowed::new_nfc()
                .normalize(&cased)
                .into_owned()
        };
        if let Some(SpecOutput::Code(code)) = &spec.output {
            return Ok(code.parse::<Code>()?.key_on(self.page));
        }
        let more_keys = self.pieces(read.more_keys.as_deref())?;
        let additional = self.pieces(read.additional_more_keys.as_deref())?;
        Ok(Key::Typed(Typed {
            output: self.output(spec.face, spec.output, &written)?,
            hint: (self.hint(read.hint.as_deref())?)
                .map(|hint| -> &'static str { written(hint).leak() }),
            more: self.more_keys(&with_additional(more_keys.clone(), additional), &written)?,
            variants: self.more_keys(&with_additional(more_keys, Vec::new()), &written)?,
        }))
    }

    fn hint(&self, hint: Option<&str>) -> Result<Option<String>, Problem> {
        let Some(hint) = hint else {
            return Ok(None);
        };
        let label = parse_hint_label(&self.texts.resolve(hint)?)?;
        Ok(Some(label).filter(|label| !label.is_empty()))
    }

    fn pieces(&self, text: Option<&str>) -> Result<Vec<String>, Problem> {
        let Some(text) = text else {
            return Ok(Vec::new());
        };
        let resolved = self.texts.resolve(text)?;
        Ok(more_key_pieces(&resolved)?
            .into_iter()
            .filter(|piece| !piece.is_empty())
            .map(str::to_owned)
            .collect())
    }

    fn more_keys(
        &self,
        pieces: &[String],
        written: &impl Fn(String) -> String,
    ) -> Result<&'static [Output], Problem> {
        let outputs = (pieces.iter())
            .filter_map(|piece| match parse_more_key(piece) {
                Ok(MoreKeyEntry::PopupArrangement) => None,
                Ok(MoreKeyEntry::Key(spec)) => Some(self.output(spec.face, spec.output, written)),
                Err(error) => Some(Err(error.into())),
            })
            .collect::<Result<Vec<_>, Problem>>()?;
        Ok(outputs.leak())
    }

    fn output(
        &self,
        face: Face,
        output: Option<SpecOutput>,
        written: &impl Fn(String) -> String,
    ) -> Result<Output, Problem> {
        let (label, text) = match (face, output) {
            (Face::Label(label), None) => (written(label.clone()), written(label)),
            (Face::Label(label), Some(SpecOutput::Text(text))) => (written(label), written(text)),
            (Face::Icon(icon), Some(SpecOutput::Text(text))) => {
                let abbreviation = self.abbreviations.of(&text).ok_or_else(|| {
                    KeyError::IconWithoutAbbreviation {
                        icon,
                        text: text.clone(),
                    }
                })?;
                (abbreviation.to_owned(), written(text))
            }
            (Face::Icon(icon), None) => return Err(KeyError::IconWithoutText(icon).into()),
            (_, Some(SpecOutput::Code(code))) => {
                return Err(KeyError::CodeAmongMoreKeys(code).into());
            }
        };
        Ok(Output {
            label: label.leak(),
            text: text.leak(),
        })
    }
}

fn with_additional(more: Vec<String>, additional: Vec<String>) -> Vec<String> {
    let is_marker = |piece: &String| piece == ADDITIONAL_MORE_KEYS_MARKER;
    if !more.iter().any(is_marker) {
        return additional.into_iter().chain(more).collect();
    }
    let mut additional = additional.into_iter();
    let mut merged: Vec<String> = (more.into_iter())
        .filter_map(|piece| {
            if is_marker(&piece) {
                additional.next()
            } else {
                Some(piece)
            }
        })
        .collect();
    merged.extend(additional);
    merged
}

#[cfg(test)]
mod tests;
