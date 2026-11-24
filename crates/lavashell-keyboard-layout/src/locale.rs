// SPDX-License-Identifier: GPL-3.0-only
use icu_locale::LocaleCanonicalizer;
use icu_locale_core::{LanguageIdentifier, Locale};

#[must_use]
pub fn canonical_locale(locale: LanguageIdentifier) -> LanguageIdentifier {
    let mut canonical = Locale::from(locale);
    let _whether_it_changed = LocaleCanonicalizer::new_extended().canonicalize(&mut canonical);
    canonical.id
}

#[cfg(test)]
mod tests;
