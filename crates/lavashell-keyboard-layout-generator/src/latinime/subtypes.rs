// SPDX-License-Identifier: GPL-3.0-only
use std::path::Path;

use icu_locale_core::{LanguageIdentifier, ParseError};
use thiserror::Error;

use super::spec::extra_value;
use super::values::Values;
use super::xml::{attribute, named, read_xml, required};
use super::{Problem, ReadError};

const DEFAULT_LAYOUT_SET: &str = "qwerty";

#[derive(Debug, Error)]
pub enum SubtypeError {
    #[error("the locale {locale} cannot be read")]
    Locale { locale: String, source: ParseError },
    #[error("the locale {0} contains a script or a variant, which LatinIME locale codes leave out")]
    LocaleParts(String),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Subtype {
    pub locale_code: String,
    pub locale: LanguageIdentifier,
    pub layout_set: String,
    pub root_locale_name: Option<String>,
}

pub fn read_subtypes(method: &Path, values: &Values) -> Result<Vec<Subtype>, ReadError> {
    read_xml(method, |input_method| {
        named(input_method, "subtype")
            .map(|subtype| {
                let locale_code = required(subtype, "subtype", "imeSubtypeLocale")?;
                let extra = attribute(subtype, "imeSubtypeExtraValue").unwrap_or_default();
                let layout_set = (extra_value(extra)?.keyboard_layout_set)
                    .or_else(|| values.layout_set_override(locale_code, extra))
                    .unwrap_or(DEFAULT_LAYOUT_SET);
                Ok(Subtype {
                    locale_code: locale_code.to_owned(),
                    locale: latinime_locale(locale_code)?,
                    layout_set: layout_set.to_owned(),
                    root_locale_name: values.root_locale_name(locale_code).map(str::to_owned),
                })
            })
            .collect::<Result<_, Problem>>()
    })
}

impl Subtype {
    pub fn without_region(&self) -> Option<Self> {
        let language = self.locale.language;
        self.locale.region.map(|_region| Self {
            locale_code: language.to_string(),
            locale: LanguageIdentifier::from(language),
            layout_set: self.layout_set.clone(),
            root_locale_name: None,
        })
    }
}

fn latinime_locale(code: &str) -> Result<LanguageIdentifier, SubtypeError> {
    let locale = LanguageIdentifier::try_from_str(&code.replace('_', "-")).map_err(|source| {
        SubtypeError::Locale {
            locale: code.to_owned(),
            source,
        }
    })?;
    if locale.script.is_some() || !locale.variants.is_empty() {
        return Err(SubtypeError::LocaleParts(code.to_owned()));
    }
    Ok(locale)
}

#[cfg(test)]
mod tests;
