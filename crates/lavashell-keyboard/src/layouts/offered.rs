// SPDX-License-Identifier: GPL-3.0-only
use super::Layout;
use icu_locale_core::LanguageIdentifier;

pub(crate) fn offered(
    candidates: &[&'static Layout],
    locales: &[LanguageIdentifier],
) -> Vec<&'static Layout> {
    let mut offered: Vec<&'static Layout> = Vec::new();
    for locale in locales {
        let mut written: Vec<&'static Layout> = (candidates.iter().copied())
            .filter(|layout| layout.written_in(locale))
            .collect();
        written.sort_by_key(|layout| !layout.made_for_region_of(locale));
        for layout in written {
            if !offered.contains(&layout) {
                offered.push(layout);
            }
        }
    }
    if offered.is_empty() {
        candidates.to_vec()
    } else {
        offered
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use icu_locale_core::langid;
    use icu_locale_core::subtags::{Language, Region, language, region};
    use lavashell_keyboard_layout::Letters;

    const fn layout(id: &'static str, language: Language, region: Option<Region>) -> Layout {
        let letters = Letters {
            off: &[],
            automatic: &[],
            manual: &[],
            locked: &[],
        };
        Layout {
            id,
            language,
            region,
            name: id,
            arrangement: id,
            letters,
            symbols: &[],
            more_symbols: &[],
        }
    }

    static ENGLISH: Layout = layout("en-qwerty", language!("en"), None);
    static FRENCH: Layout = layout("fr-azerty", language!("fr"), None);
    static PORTUGUESE: Layout = layout("pt-qwerty", language!("pt"), None);
    static GERMAN: Layout = layout("de-qwertz", language!("de"), None);
    static TAMIL: Layout = layout("ta-tamil", language!("ta"), None);
    static TAMIL_SRI_LANKA: Layout = layout("ta-LK-tamil", language!("ta"), Some(region!("LK")));

    fn ids(layouts: Vec<&Layout>) -> Vec<&str> {
        layouts.into_iter().map(|layout| layout.id).collect()
    }

    #[test]
    fn a_locale_asks_for_the_layouts_for_its_primary_language_in_the_order_of_the_locales() {
        assert_eq!(
            ids(offered(
                &[&ENGLISH, &FRENCH, &PORTUGUESE, &GERMAN],
                &[
                    langid!("de-AT"),
                    langid!("en-US"),
                    langid!("DE"),
                    langid!("fr")
                ]
            )),
            ["de-qwertz", "en-qwerty", "fr-azerty"],
            "a language comes once, at its first locale"
        );
        assert_eq!(
            ids(offered(
                &[&PORTUGUESE, &ENGLISH],
                &[langid!("en"), langid!("pt-BR")]
            )),
            ["en-qwerty", "pt-qwerty"]
        );
    }

    #[test]
    fn a_locale_asks_first_for_the_layouts_made_for_its_region() {
        let candidates = [&TAMIL, &TAMIL_SRI_LANKA];
        assert_eq!(
            ids(offered(&candidates, &[langid!("ta-LK")])),
            ["ta-LK-tamil", "ta-tamil"]
        );
        assert_eq!(
            ids(offered(&candidates, &[langid!("ta-SG")])),
            ["ta-tamil", "ta-LK-tamil"]
        );
    }

    #[test]
    fn a_language_whose_layout_is_missing_offers_every_candidate_in_its_order() {
        let candidates = [&GERMAN, &ENGLISH];
        let all = ["de-qwertz", "en-qwerty"];
        assert_eq!(ids(offered(&candidates, &[langid!("ja-JP")])), all);
        assert_eq!(ids(offered(&candidates, &[])), all);
        let no_layouts: [&Layout; 0] = [];
        assert_eq!(offered(&[], &[langid!("ja-JP")]), no_layouts);
    }
}
