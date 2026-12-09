// SPDX-License-Identifier: GPL-3.0-only
use crate::error::WebPlatformError;
use crate::listeners::{DomEvent, EventListener};
use crate::media_query::match_media;
use lavashell_core::FlagSet;
use lavashell_web_host::{MediaQuery, MediaQueryMatches};
use std::cell::Cell;
use std::rc::Rc;
use web_sys::{MediaQueryListEvent, Window};

pub(crate) struct WatchedPreferences {
    listeners: Vec<EventListener>,
    pub(crate) matches: MediaQueryMatches,
}

impl Drop for WatchedPreferences {
    fn drop(&mut self) {
        self.listeners.clear();
    }
}

// https://www.w3.org/TR/2026/WD-mediaqueries-5-20260219/#mf-user-preferences
fn media_query_text(query: MediaQuery) -> &'static str {
    match query {
        MediaQuery::PrefersDarkColorScheme => "(prefers-color-scheme: dark)",
        MediaQuery::PrefersReducedMotion => "(prefers-reduced-motion: reduce)",
        MediaQuery::PrefersMoreContrast => "(prefers-contrast: more)",
        MediaQuery::PrefersReducedTransparency => "(prefers-reduced-transparency: reduce)",
    }
}

impl WatchedPreferences {
    pub(crate) fn watch(
        window: &Window,
        report: impl Fn(MediaQueryMatches) + 'static,
    ) -> Result<Self, WebPlatformError> {
        let lists = (MediaQuery::ALL.into_iter())
            .map(|query| Ok((query, match_media(window, media_query_text(query))?)))
            .collect::<Result<Vec<_>, WebPlatformError>>()?;
        let matches = MediaQueryMatches::new(
            (lists.iter())
                .filter(|(_, list)| list.matches())
                .map(|(query, _)| *query),
        );
        let current = Rc::new(Cell::new(matches));
        let report = Rc::new(report);
        let listeners = (lists.into_iter())
            .map(|(query, list)| {
                let current = Rc::clone(&current);
                let report = Rc::clone(&report);
                EventListener::listen(
                    &list,
                    DomEvent::Change,
                    move |change: MediaQueryListEvent| {
                        let earlier = current.get();
                        let changed = if change.matches() {
                            earlier.with(query)
                        } else {
                            earlier.without(query)
                        };
                        current.set(changed);
                        if changed != earlier {
                            report(changed);
                        }
                    },
                )
            })
            .collect::<Result<Vec<_>, WebPlatformError>>()?;
        Ok(Self { listeners, matches })
    }
}
