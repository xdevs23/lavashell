// SPDX-License-Identifier: GPL-3.0-only
use icu_locale_core::subtags::region;

use super::*;
use crate::fixtures::{Checkout, METHOD, TEST_KEYBOARD, TEST_LAYOUT_SET, TestError};

const KEYBOARD: &str = r#"<Keyboard xmlns:latin="urn:latin">
    <Row latin:keyWidth="10%p">
        <Key latin:keySpec="a" />
        <Key latin:keySpec="!text/keyspec_currency" />
        <Key latin:keySpec="!icon/space_key|!code/key_space" latin:keyWidth="50%p" />
    </Row>
</Keyboard>"#;

const KEYBOARD_WITH_BRITISH_KEY: &str = r#"<Keyboard xmlns:latin="urn:latin">
    <Row latin:keyWidth="10%p">
        <switch>
            <case latin:countryCode="GB"><Key latin:keySpec="b" /></case>
            <default><Key latin:keySpec="a" /></default>
        </switch>
    </Row>
</Keyboard>"#;

const KEYBOARD_WITH_TAGALOG_KEY: &str = r#"<Keyboard xmlns:latin="urn:latin">
    <Row latin:keyWidth="10%p">
        <switch>
            <case latin:localeCode="tl"><Key latin:keySpec="b" /></case>
            <default><Key latin:keySpec="a" /></default>
        </switch>
    </Row>
</Keyboard>"#;

const KEYBOARD_WITH_NARROW_SPACE: &str = r#"<Keyboard xmlns:latin="urn:latin">
    <Row latin:keyWidth="10%p"><Key latin:keySpec="!icon/space_key|!code/key_space" /></Row>
</Keyboard>"#;

const SRI_LANKAN_TABLE: &str =
    "tools/make-keyboard-text/res/values-ta-rLK/donottranslate-more-keys.xml";

const GERMAN: &str = r#"<input-method xmlns:ime="urn:ime">
    <subtype ime:imeSubtypeLocale="de" ime:imeSubtypeExtraValue="KeyboardLayoutSet=test" />
</input-method>"#;

const NO_LANGUAGE_ARABIC_HEBREW_AND_GERMAN: &str = r#"<input-method xmlns:ime="urn:ime">
    <subtype ime:imeSubtypeLocale="zz" ime:imeSubtypeExtraValue="KeyboardLayoutSet=test" />
    <subtype ime:imeSubtypeLocale="ar" ime:imeSubtypeExtraValue="KeyboardLayoutSet=test" />
    <subtype ime:imeSubtypeLocale="iw" ime:imeSubtypeExtraValue="KeyboardLayoutSet=test" />
    <subtype ime:imeSubtypeLocale="de" ime:imeSubtypeExtraValue="KeyboardLayoutSet=test" />
</input-method>"#;

const SRI_LANKAN_AND_INDIAN_TAMIL: &str = r#"<input-method xmlns:ime="urn:ime">
    <subtype ime:imeSubtypeLocale="ta_LK" ime:imeSubtypeExtraValue="KeyboardLayoutSet=test" />
    <subtype ime:imeSubtypeLocale="ta_IN" ime:imeSubtypeExtraValue="KeyboardLayoutSet=test" />
</input-method>"#;

const AMERICAN_AND_BRITISH_ENGLISH: &str = r#"<input-method xmlns:ime="urn:ime">
    <subtype ime:imeSubtypeLocale="en_US" ime:imeSubtypeExtraValue="KeyboardLayoutSet=test" />
    <subtype ime:imeSubtypeLocale="en_GB" ime:imeSubtypeExtraValue="KeyboardLayoutSet=test" />
</input-method>"#;

const TAGALOG_AND_FILIPINO: &str = r#"<input-method xmlns:ime="urn:ime">
    <subtype ime:imeSubtypeLocale="tl" ime:imeSubtypeExtraValue="KeyboardLayoutSet=test" />
    <subtype ime:imeSubtypeLocale="fil" ime:imeSubtypeExtraValue="KeyboardLayoutSet=test" />
</input-method>"#;

const HINGLISH_AND_GERMAN: &str = r#"<input-method xmlns:ime="urn:ime">
    <subtype ime:imeSubtypeLocale="hi_ZZ" ime:imeSubtypeExtraValue="KeyboardLayoutSet=test" />
    <subtype ime:imeSubtypeLocale="de" ime:imeSubtypeExtraValue="KeyboardLayoutSet=test" />
</input-method>"#;

const PREDEFINED_AND_UNLISTED_LAYOUT_SETS: &str = r#"<input-method xmlns:ime="urn:ime">
    <subtype ime:imeSubtypeLocale="de" ime:imeSubtypeExtraValue="KeyboardLayoutSet=qwerty" />
    <subtype ime:imeSubtypeLocale="en_US" ime:imeSubtypeExtraValue="KeyboardLayoutSet=pc_qwerty" />
</input-method>"#;

fn checkout_with(keyboard: &str, method: &str) -> Result<Checkout, TestError> {
    let checkout = Checkout::new()?;
    checkout.write(METHOD, method)?;
    checkout.write(TEST_KEYBOARD, keyboard)?;
    Ok(checkout)
}

fn shipped(keyboard: &str, method: &str) -> Result<Vec<Layout>, TestError> {
    let checkout = checkout_with(keyboard, method)?;
    Ok(shipped_layouts(&checkout.latinime()?)?)
}

fn ids(layouts: &[Layout]) -> Vec<&'static str> {
    layouts.iter().map(|layout| layout.id).collect()
}

#[test]
fn subtypes_without_a_language_ship_no_layout_and_right_to_left_subtypes_ship_theirs()
-> Result<(), TestError> {
    let layouts = shipped(KEYBOARD, NO_LANGUAGE_ARABIC_HEBREW_AND_GERMAN)?;
    assert_eq!(ids(&layouts), ["ar-test", "he-test", "de-test"]);
    let names: Vec<&str> = layouts.iter().map(|layout| layout.name).collect();
    let native = ([language!("ar"), language!("he"), language!("de")].into_iter())
        .map(native_name)
        .collect::<Result<Vec<String>, _>>()?;
    assert_eq!(names, native);
    Ok(())
}

#[test]
fn a_layout_whose_keys_change_with_a_regional_text_table_has_the_region_in_its_id()
-> Result<(), TestError> {
    let checkout = checkout_with(KEYBOARD, SRI_LANKAN_AND_INDIAN_TAMIL)?;
    checkout.write(
        SRI_LANKAN_TABLE,
        r#"<resources><string name="keyspec_currency">රු</string></resources>"#,
    )?;
    let layouts = shipped_layouts(&checkout.latinime()?)?;
    assert_eq!(ids(&layouts), ["ta-LK-test", "ta-test"]);
    let regions: Vec<Option<Region>> = layouts.iter().map(|layout| layout.region).collect();
    assert_eq!(regions, [Some(region!("LK")), None]);
    Ok(())
}

#[test]
fn subtypes_giving_one_layout_the_same_keys_ship_it_once() -> Result<(), TestError> {
    let layouts = shipped(KEYBOARD, AMERICAN_AND_BRITISH_ENGLISH)?;
    assert_eq!(ids(&layouts), ["en-test"]);
    Ok(())
}

#[test]
fn a_layout_whose_keys_change_with_the_country_has_the_region_in_its_id() -> Result<(), TestError> {
    let layouts = shipped(KEYBOARD_WITH_BRITISH_KEY, AMERICAN_AND_BRITISH_ENGLISH)?;
    assert_eq!(ids(&layouts), ["en-test", "en-GB-test"]);
    Ok(())
}

#[test]
fn subtypes_of_one_canonical_language_giving_one_layout_different_keys_fail()
-> Result<(), TestError> {
    let checkout = checkout_with(KEYBOARD_WITH_TAGALOG_KEY, TAGALOG_AND_FILIPINO)?;
    assert!(matches!(
        shipped_layouts(&checkout.latinime()?),
        Err(ShippingError::DifferentDuplicates(id)) if id.to_string() == "fil-test"
    ));
    Ok(())
}

#[test]
fn the_hide_key_opens_each_row_with_the_space_bar_and_its_width_comes_from_the_space_bar()
-> Result<(), TestError> {
    let layouts = shipped(KEYBOARD, GERMAN)?;
    let layout = layouts.first().ok_or(TestError::Missing("a layout"))?;
    let row: Vec<(Option<Key>, Percent)> = (layout.letters.off.iter().copied().flatten())
        .map(|slot| {
            (
                slot.key.filter(|key| !matches!(key, Key::Typed(_))),
                slot.span,
            )
        })
        .collect();
    assert_eq!(
        row,
        [
            (Some(Key::Hide), Percent::from_percent(10)),
            (None, Percent::from_percent(10)),
            (None, Percent::from_percent(10)),
            (Some(Key::Space), Percent::from_percent(40)),
        ]
    );
    Ok(())
}

#[test]
fn a_space_bar_too_narrow_to_give_up_the_width_of_the_hide_key_fails() -> Result<(), TestError> {
    let checkout = checkout_with(KEYBOARD_WITH_NARROW_SPACE, GERMAN)?;
    assert!(matches!(
        shipped_layouts(&checkout.latinime()?),
        Err(ShippingError::NarrowSpace(id)) if id.to_string() == "de-test"
    ));
    Ok(())
}

#[test]
fn a_layout_is_named_by_the_root_locale_list_or_else_by_its_language_in_that_language()
-> Result<(), TestError> {
    let layouts = shipped(KEYBOARD, HINGLISH_AND_GERMAN)?;
    let names: Vec<&str> = layouts.iter().map(|layout| layout.name).collect();
    assert_eq!(names, ["Hinglish", native_name(language!("de"))?.as_str()]);
    Ok(())
}

#[test]
fn an_arrangement_is_named_by_the_predefined_names_or_else_by_the_words_of_its_layout_set()
-> Result<(), TestError> {
    let checkout = checkout_with(KEYBOARD, PREDEFINED_AND_UNLISTED_LAYOUT_SETS)?;
    checkout.write(
        "java/res/xml/keyboard_layout_set_qwerty.xml",
        TEST_LAYOUT_SET,
    )?;
    checkout.write(
        "java/res/xml/keyboard_layout_set_pc_qwerty.xml",
        TEST_LAYOUT_SET,
    )?;
    let layouts = shipped_layouts(&checkout.latinime()?)?;
    let arrangements: Vec<&str> = layouts.iter().map(|layout| layout.arrangement).collect();
    assert_eq!(arrangements, ["QWERTY", "Pc Qwerty"]);
    Ok(())
}
