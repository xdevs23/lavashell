// SPDX-License-Identifier: GPL-3.0-only
use super::popups::{bounds, host_at, long_press};
use super::*;
use icu_locale_core::langid;
use std::collections::BTreeMap;

const RIGHT_TO_LEFT: [&Layout; 3] = [
    ShippedLayouts::AR_ARABIC,
    ShippedLayouts::FA_FARSI,
    ShippedLayouts::HE_HEBREW,
];

const PAGES: [(Page, &str); 3] = [
    (Page::Letters, "Letters"),
    (Page::Symbols, "Symbols"),
    (Page::MoreSymbols, "More symbols"),
];

fn shown_in(direction: LayoutDirection, layout: &'static Layout) -> Result<Host, TestError> {
    let mut host = host_at(Placement::FullWidth, vec![layout])?;
    host.platform(|facts| facts.layout_direction = direction);
    host.settle()?;
    Ok(host)
}

fn key_bounds_by_label(host: &Host) -> BTreeMap<String, Vec<Rect>> {
    let mut keys: BTreeMap<String, Vec<Rect>> = BTreeMap::new();
    for node in host.view.accessibility().nodes.values() {
        if let (Role::Button, Some(name)) = (&node.role, &node.name) {
            keys.entry(name.clone()).or_default().push(node.bounds);
        }
    }
    keys
}

fn only_key(keys: &BTreeMap<String, Vec<Rect>>, label: &str) -> Rect {
    let named = keys.get(label).map_or(&[][..], Vec::as_slice);
    assert_eq!(named.len(), 1, "one key shows {label}");
    named[0]
}

fn typed_rows(layout: &Layout, page: Page) -> Vec<Vec<Typed>> {
    (layout.rows(page, Shift::Off).iter())
        .map(|row| {
            (row.iter())
                .filter_map(|slot| match slot.key {
                    Some(Cap::Typed(typed)) => Some(typed),
                    _ => None,
                })
                .collect()
        })
        .collect()
}

#[test]
fn arabic_farsi_and_hebrew_ship_with_typed_keys_on_every_page() {
    for layout in RIGHT_TO_LEFT {
        assert_eq!(ShippedLayouts::find(layout.id), Some(layout));
        for (page, _) in PAGES {
            let rows = typed_rows(layout, page);
            assert!(rows.len() >= 3, "{} has rows on {page:?}", layout.id);
            assert!(
                rows.iter().take(3).all(|row| !row.is_empty()),
                "{} types from each of its upper rows on {page:?}",
                layout.id
            );
        }
    }
}

#[test]
fn a_platform_in_arabic_farsi_or_hebrew_shows_its_layout_even_under_the_deprecated_hebrew_code()
-> Result<(), TestError> {
    let platforms = [
        (langid!("ar-EG"), ShippedLayouts::AR_ARABIC),
        (langid!("fa-IR"), ShippedLayouts::FA_FARSI),
        (langid!("he-IL"), ShippedLayouts::HE_HEBREW),
        (langid!("iw-IL"), ShippedLayouts::HE_HEBREW),
    ];
    for (locale, layout) in platforms {
        let settings = KeyboardSettings {
            layouts: ShippedLayouts::ALL.to_vec(),
            ..settings()
        };
        let facts = PlatformFacts {
            locales: vec![locale.clone()],
            ..lavashell_test_fixtures::facts()
        };
        let mut host = Host::on(settings, facts)?;
        host.start(TextHints::default(), "")?;
        let space = node(&host.view, &Role::Button, "Space")?;
        assert_eq!(
            space.value,
            Some(AccessibleValue::Text(layout.name.to_owned())),
            "{locale}"
        );
    }
    Ok(())
}

fn type_every_key_from_its_physical_place_in_either_direction(
    layout: &'static Layout,
) -> Result<(), TestError> {
    let mut places_by_direction = Vec::new();
    for direction in LayoutDirection::ALL {
        let mut host = shown_in(direction, layout)?;
        let (mut places, mut typed) = (Vec::new(), Vec::new());
        for (page, name) in PAGES {
            if page != Page::Letters {
                tap(&mut host.view, name)?;
                host.settle()?;
            }
            let keys = key_bounds_by_label(&host);
            for row in typed_rows(layout, page) {
                let bounds: Vec<Rect> = (row.iter())
                    .map(|key| only_key(&keys, key.output.label))
                    .collect();
                assert!(
                    bounds.is_sorted_by(|left, right| left.x < right.x),
                    "{} {direction:?} {page:?}: keys lie in the order of their row",
                    layout.id
                );
                for (key, at) in row.iter().zip(&bounds) {
                    host.view.input(InputEvent::Press(at.center()));
                    host.view.input(InputEvent::Release(at.center()));
                    typed.push(Host::commit(key.output.text));
                }
                host.frame()?;
                places.extend(bounds);
            }
        }
        assert_eq!(host.sent(), typed, "{} {direction:?}", layout.id);
        places_by_direction.push(places);
    }
    assert_eq!(
        places_by_direction[0], places_by_direction[1],
        "{}",
        layout.id
    );
    Ok(())
}

#[test]
fn every_arabic_key_types_its_text_from_its_physical_place_in_either_direction()
-> Result<(), TestError> {
    type_every_key_from_its_physical_place_in_either_direction(ShippedLayouts::AR_ARABIC)
}

#[test]
fn every_farsi_key_types_its_text_from_its_physical_place_in_either_direction()
-> Result<(), TestError> {
    type_every_key_from_its_physical_place_in_either_direction(ShippedLayouts::FA_FARSI)
}

#[test]
fn every_hebrew_key_types_its_text_from_its_physical_place_in_either_direction()
-> Result<(), TestError> {
    type_every_key_from_its_physical_place_in_either_direction(ShippedLayouts::HE_HEBREW)
}

fn show(host: &mut Host, page: Page) -> Result<(), TestError> {
    for (shown, name) in PAGES.into_iter().skip(1) {
        tap(&mut host.view, name)?;
        host.settle()?;
        if shown == page {
            break;
        }
    }
    Ok(())
}

#[test]
fn a_more_key_showing_another_label_than_its_text_types_its_text_in_either_direction()
-> Result<(), TestError> {
    for layout in RIGHT_TO_LEFT {
        let (page, key, more) = (PAGES.iter())
            .flat_map(|(page, _)| {
                (typed_rows(layout, *page).into_iter().flatten()).map(move |key| (*page, key))
            })
            .find_map(|(page, key)| {
                let first = key.more.first()?;
                (first.label != first.text).then_some((page, key, *first))
            })
            .ok_or(TestError::NoRelabelledMoreKey(layout.id))?;
        let mut entries = Vec::new();
        for direction in LayoutDirection::ALL {
            let mut host = shown_in(direction, layout)?;
            if page != Page::Letters {
                show(&mut host, page)?;
            }
            long_press(&mut host, key.output.label)?;
            let entry = bounds(&host, &Role::MenuItem, more.label)?;
            let at = entry.center();
            host.view.input(InputEvent::TouchMove(finger(1, at)));
            host.view.input(InputEvent::TouchUp(finger(1, at)));
            host.frame()?;
            assert_eq!(
                host.sent(),
                [Host::commit(more.text)],
                "{} {direction:?}",
                layout.id
            );
            entries.push(entry);
        }
        assert_eq!(entries[0], entries[1], "{}", layout.id);
    }
    Ok(())
}
