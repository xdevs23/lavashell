// SPDX-License-Identifier: GPL-3.0-only
use super::*;
use icu_locale_core::langid;
use lavashell_actor::{Closed, Receiver, mailbox};
use lavashell_platform::PlatformEvent;
use lavashell_renderer_vulkan::HeadlessBackend;
use lavashell_test_fixtures::{FrameFailure, ReportReading, Reported, read_report};
use lavashell_test_platform_stand_ins::{NoControl, links_discarding_reports};
use std::sync::mpsc::{self, SendError};

fn languages_of(variables: &[(&str, &str)]) -> Vec<LanguageIdentifier> {
    languages_of_environment(|name| {
        (variables.iter())
            .find(|(variable, _)| *variable == name)
            .map(|(_, value)| OsString::from(value))
    })
}

#[test]
fn posix_locale_names_and_language_tags_keep_the_order_of_the_language_priority() {
    assert_eq!(
        languages_of(&[
            ("LANG", "de_DE.UTF-8"),
            ("LANGUAGE", "de_DE.UTF-8:en_US@euro:fr-CA")
        ]),
        [langid!("de-DE"), langid!("en-US"), langid!("fr-CA")]
    );
}

#[test]
fn the_codeset_and_the_modifier_of_the_locale_name_are_dropped() {
    assert_eq!(
        languages_of(&[("LANG", "sr_RS.UTF-8@latin")]),
        [langid!("sr-RS")]
    );
}

#[test]
fn languages_that_differ_only_in_spelling_are_reported_once_in_their_first_place() {
    assert_eq!(
        languages_of(&[
            ("LANG", "en_US.UTF-8"),
            ("LANGUAGE", "en_US:de:EN-US:en_US.UTF-8")
        ]),
        [langid!("en-US"), langid!("de")]
    );
}

#[test]
fn names_in_the_language_priority_that_are_not_a_language_are_dropped() {
    assert_eq!(
        languages_of(&[("LANG", "de_DE.UTF-8"), ("LANGUAGE", "C::not a tag:fr")]),
        [langid!("fr")]
    );
}

#[test]
fn the_language_priority_replaces_the_locale_of_the_messages() {
    assert_eq!(
        languages_of(&[("LANG", "en_US.UTF-8"), ("LANGUAGE", "de:fr")]),
        [langid!("de"), langid!("fr")]
    );
}

#[test]
fn the_locale_of_the_messages_is_read_from_the_first_variable_set_in_posix_precedence() {
    let all = ("LC_ALL", "pt_BR.UTF-8");
    let messages = ("LC_MESSAGES", "fr_FR.UTF-8");
    let lang = ("LANG", "de_DE.UTF-8");
    assert_eq!(languages_of(&[lang, messages, all]), [langid!("pt-BR")]);
    assert_eq!(languages_of(&[lang, messages]), [langid!("fr-FR")]);
    assert_eq!(languages_of(&[lang]), [langid!("de-DE")]);
    assert_eq!(
        languages_of(&[lang, ("LC_MESSAGES", ""), ("LC_ALL", "")]),
        [langid!("de-DE")]
    );
}

#[test]
fn the_posix_locale_ignores_the_language_priority() {
    for posix in ["C", "POSIX", "C.UTF-8"] {
        assert_eq!(
            languages_of(&[
                ("LANG", "de_DE.UTF-8"),
                ("LANGUAGE", "fr:de"),
                ("LC_ALL", posix)
            ]),
            []
        );
        assert_eq!(languages_of(&[("LANG", posix), ("LANGUAGE", "fr:de")]), []);
    }
}

#[test]
fn an_environment_without_a_locale_ignores_the_language_priority() {
    assert_eq!(languages_of(&[("LANGUAGE", "fr:de")]), []);
    assert_eq!(languages_of(&[]), []);
}

#[derive(Debug, thiserror::Error)]
enum TestError {
    #[error(transparent)]
    View(#[from] Closed),
    #[error(transparent)]
    Frame(#[from] FrameFailure),
    #[error("the view received an event that is not the report of a local")]
    NotALocalReport,
}

struct ReadsTheViewWhenServed {
    view: Receiver<PlatformEvent>,
    arrived_before_serve: mpsc::Sender<Vec<PlatformEvent>>,
}

impl Platform for ReadsTheViewWhenServed {
    type Setup = ();
    type Error = Closed;
    type Backend = HeadlessBackend;
    type Control = NoControl;

    fn connect((): ()) -> Result<Connection<Self>, Closed> {
        Err(Closed)
    }

    fn capabilities(&self) -> BTreeSet<Capability> {
        BTreeSet::new()
    }

    fn frame_work_hints(&self) -> Option<std::sync::Arc<dyn lavashell_platform::FrameWorkHints>> {
        None
    }

    fn serve(self, _links: PlatformLinks<NoControl, HeadlessBackend>) -> Result<(), Closed> {
        let arrived = self.view.take_arrived()?;
        (self.arrived_before_serve.send(arrived)).map_err(|SendError(_unreceived)| Closed)
    }
}

fn locales_reported_before_serve(
    languages: Vec<LanguageIdentifier>,
) -> Result<Vec<ReportReading<Vec<LanguageIdentifier>>>, TestError> {
    let (sender, view) = mailbox::<PlatformEvent>();
    let (arrived_before_serve, arrived) = mpsc::channel();
    let mut links = links_discarding_reports();
    links.reports.view = sender.outlet(|event| event);
    let display = ReadsTheViewWhenServed {
        view,
        arrived_before_serve,
    };
    WithEnvironmentLocales { display, languages }.serve(links)?;
    let arrived = arrived
        .recv()
        .map_err(|_served_without_reading_the_view| Closed)?;
    (arrived.iter())
        .map(|event| match event {
            PlatformEvent::Local(report) => Ok(read_report(report, &LOCALES)?),
            _ => Err(TestError::NotALocalReport),
        })
        .collect()
}

#[test]
fn the_languages_reach_the_view_before_the_display_serves() -> Result<(), TestError> {
    assert_eq!(
        locales_reported_before_serve(vec![langid!("de-DE"), langid!("fr")])?,
        [Reported::Value(vec![langid!("de-DE"), langid!("fr")])]
    );
    Ok(())
}

#[test]
fn no_language_withdraws_the_locales_before_the_display_serves() -> Result<(), TestError> {
    assert_eq!(
        locales_reported_before_serve(Vec::new())?,
        [Reported::Withdrawn]
    );
    Ok(())
}
