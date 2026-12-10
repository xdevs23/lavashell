// SPDX-License-Identifier: GPL-3.0-only
use icu_locale_core::LanguageIdentifier;
use lavashell_core::local::LocalReport;
use lavashell_core::platform::LOCALES;
use lavashell_platform::{Capability, Connection, FrameWorkHints, Platform, PlatformLinks};
use std::collections::{BTreeSet, HashSet};
use std::env;
use std::ffi::OsString;
use std::sync::Arc;

// https://www.gnu.org/software/gettext/manual/html_node/The-LANGUAGE-variable.html
const MESSAGES_LOCALE_VARIABLES: [&str; 3] = ["LC_ALL", "LC_MESSAGES", "LANG"];
const LANGUAGE_PRIORITY_VARIABLE: &str = "LANGUAGE";

pub struct WithEnvironmentLocales<D> {
    display: D,
    languages: Vec<LanguageIdentifier>,
}

impl<D: Platform> Platform for WithEnvironmentLocales<D> {
    type Setup = D::Setup;
    type Error = D::Error;
    type Backend = D::Backend;
    type Control = D::Control;

    fn connect(setup: D::Setup) -> Result<Connection<Self>, D::Error> {
        let languages = languages_of_environment(|name| env::var_os(name));
        Ok(D::connect(setup)?.map_platform(|display| Self { display, languages }))
    }

    fn capabilities(&self) -> BTreeSet<Capability> {
        self.display.capabilities()
    }

    fn frame_work_hints(&self) -> Option<Arc<dyn FrameWorkHints>> {
        self.display.frame_work_hints()
    }

    fn serve(self, links: PlatformLinks<D::Control, D::Backend>) -> Result<(), D::Error> {
        let report = LocalReport::value(&LOCALES, self.languages);
        let _closed_view_ends_the_display_it_serves = links.reports.view.push(report.into());
        self.display.serve(links)
    }
}

enum LocaleName {
    Posix,
    Language(LanguageIdentifier),
    Unknown,
}

impl LocaleName {
    fn read(name: &str) -> Self {
        let (language, _codeset_and_modifier) = name.split_once(['.', '@']).unwrap_or((name, ""));
        match language {
            "C" | "POSIX" => Self::Posix,
            _ => (language.replace('_', "-").parse()).map_or(Self::Unknown, Self::Language),
        }
    }

    fn into_language(self) -> Option<LanguageIdentifier> {
        match self {
            Self::Language(language) => Some(language),
            Self::Posix | Self::Unknown => None,
        }
    }
}

fn languages_of_environment(
    read_variable: impl Fn(&str) -> Option<OsString>,
) -> Vec<LanguageIdentifier> {
    let read_set = |name: &str| read_variable(name).filter(|value| !value.is_empty());
    let Some(locale) = MESSAGES_LOCALE_VARIABLES.into_iter().find_map(&read_set) else {
        return Vec::new();
    };
    if let Some(LocaleName::Posix) = locale.to_str().map(LocaleName::read) {
        return Vec::new();
    }
    let names = read_set(LANGUAGE_PRIORITY_VARIABLE).unwrap_or(locale);
    let mut seen = HashSet::new();
    (names.to_str().into_iter())
        .flat_map(|names| names.split(':'))
        .filter_map(|name| LocaleName::read(name).into_language())
        .filter(|language| seen.insert(language.clone()))
        .collect()
}

#[cfg(test)]
#[path = "environment_locales/tests.rs"]
mod tests;
