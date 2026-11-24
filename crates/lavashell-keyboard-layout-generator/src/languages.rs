// SPDX-License-Identifier: GPL-3.0-only
use icu_experimental::displaynames::multi::LanguageDisplayNames;
use icu_experimental::displaynames::{DisplayNamesOptions, DisplayNamesPreferences};
use icu_locale::LocaleDirectionality;
use icu_locale_core::LanguageIdentifier;
use icu_locale_core::subtags::Language;
use thiserror::Error;

use crate::casing::titlecased;

#[derive(Debug, Error)]
pub enum LanguageError {
    #[error("the data for the language {0} cannot be loaded")]
    Data(Language, #[source] icu_provider::DataError),
    #[error("the language {0} does not have a name in its own language")]
    NoNativeName(Language),
}

pub fn writes_right_to_left(locale: &LanguageIdentifier) -> bool {
    LocaleDirectionality::new_common().is_right_to_left(locale)
}

pub fn native_name(language: Language) -> Result<String, LanguageError> {
    let reader = LanguageIdentifier::from(language);
    let names = LanguageDisplayNames::try_new(
        DisplayNamesPreferences::from(&reader),
        DisplayNamesOptions::default(),
    )
    .map_err(|source| LanguageError::Data(language, source))?;
    let name = names
        .of(language)
        .ok_or(LanguageError::NoNativeName(language))?;
    Ok(titlecased(name, &reader))
}
