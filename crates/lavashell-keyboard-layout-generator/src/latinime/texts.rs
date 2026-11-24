// SPDX-License-Identifier: GPL-3.0-only
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use icu_locale_core::LanguageIdentifier;
use thiserror::Error;

use super::spec::{TextPiece, string_resource, text_pieces};
use super::xml::{named, read_xml, required, text};
use super::{Problem, ReadError};

const TABLE_FILE: &str = "donottranslate-more-keys.xml";

#[derive(Debug, Error)]
pub enum TextError {
    #[error("the text {0} is missing from every text table")]
    Missing(String),
    #[error("the text {0} refers back to itself")]
    Cycle(String),
}

struct Table(BTreeMap<String, String>);

impl Table {
    fn read(file: &Path) -> Result<Self, ReadError> {
        read_xml(file, |resources| {
            named(resources, "string")
                .map(|string| {
                    let name = required(string, "string", "name")?.to_owned();
                    Ok((name, string_resource(text(string))?))
                })
                .collect::<Result<_, Problem>>()
                .map(Self)
        })
    }
}

pub struct TextTables {
    directory: PathBuf,
    default: Table,
}

impl TextTables {
    pub fn read(directory: PathBuf) -> Result<Self, ReadError> {
        let default = Table::read(&directory.join("values").join(TABLE_FILE))?;
        Ok(Self { directory, default })
    }

    pub fn of(&self, locale: &LanguageIdentifier) -> Result<Texts<'_>, ReadError> {
        let language = locale.language;
        let table = |directory: String| {
            Some(self.directory.join(directory).join(TABLE_FILE)).filter(|file| file.is_file())
        };
        let own = (locale.region)
            .and_then(|region| table(format!("values-{language}-r{region}")))
            .or_else(|| table(format!("values-{language}")));
        Ok(Texts {
            own: own.map(|file| Table::read(&file)).transpose()?,
            default: &self.default,
        })
    }
}

pub struct Texts<'a> {
    own: Option<Table>,
    default: &'a Table,
}

impl Texts<'_> {
    fn text(&self, name: &str) -> Result<&str, TextError> {
        (self.own.as_ref())
            .and_then(|own| own.0.get(name))
            .or_else(|| self.default.0.get(name))
            .map(String::as_str)
            .ok_or_else(|| TextError::Missing(name.to_owned()))
    }

    pub fn resolve(&self, text: &str) -> Result<String, Problem> {
        self.resolve_within(text, &[])
    }

    fn resolve_within(&self, text: &str, referring: &[&str]) -> Result<String, Problem> {
        text_pieces(text)?
            .into_iter()
            .map(|piece| match piece {
                TextPiece::Literal(literal) => Ok(literal.to_owned()),
                TextPiece::Reference(name) if referring.contains(&name) => {
                    Err(TextError::Cycle(name.to_owned()).into())
                }
                TextPiece::Reference(name) => {
                    let chain: Vec<&str> = referring.iter().copied().chain([name]).collect();
                    self.resolve_within(self.text(name)?, &chain)
                }
            })
            .collect()
    }
}

#[cfg(test)]
mod tests;
