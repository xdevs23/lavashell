// SPDX-License-Identifier: GPL-3.0-only
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use serde::Deserialize;
use thiserror::Error;

#[derive(Debug, Error)]
pub enum AbbreviationsError {
    #[error("cannot read the Unicode name aliases in {}", .file.display())]
    Read { file: PathBuf, source: csv::Error },
    #[error("the Unicode name aliases contain {0}, which is not a code point")]
    CodePoint(String),
}

#[derive(Deserialize)]
#[serde(rename_all = "lowercase")]
enum AliasKind {
    Correction,
    Control,
    Alternate,
    Figment,
    Abbreviation,
}

#[derive(Deserialize)]
struct NameAlias {
    code_point: String,
    alias: String,
    kind: AliasKind,
}

pub struct Abbreviations(BTreeMap<char, String>);

impl Abbreviations {
    pub fn read(file: &Path) -> Result<Self, AbbreviationsError> {
        let unreadable = |source| AbbreviationsError::Read {
            file: file.to_path_buf(),
            source,
        };
        let aliases: Vec<NameAlias> = csv::ReaderBuilder::new()
            .delimiter(b';')
            .comment(Some(b'#'))
            .has_headers(false)
            .from_path(file)
            .map_err(unreadable)?
            .into_deserialize()
            .collect::<Result<_, _>>()
            .map_err(unreadable)?;
        let mut abbreviations = BTreeMap::new();
        for alias in aliases {
            if let AliasKind::Abbreviation = alias.kind {
                let character = (u32::from_str_radix(&alias.code_point, 16).ok())
                    .and_then(char::from_u32)
                    .ok_or(AbbreviationsError::CodePoint(alias.code_point))?;
                let _first_abbreviation = abbreviations.entry(character).or_insert(alias.alias);
            }
        }
        Ok(Self(abbreviations))
    }

    pub fn of(&self, text: &str) -> Option<&str> {
        let mut characters = text.chars();
        match (characters.next(), characters.next()) {
            (Some(character), None) => self.0.get(&character).map(String::as_str),
            _ => None,
        }
    }
}
