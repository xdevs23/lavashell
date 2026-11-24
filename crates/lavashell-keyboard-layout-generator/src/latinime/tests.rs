// SPDX-License-Identifier: GPL-3.0-only
use std::error::Error;
use std::iter::successors;

use lavashell_keyboard_layout::{Key, Output, Rows, Typed};

use super::*;
use crate::fixtures::{Checkout, METHOD, TEST_KEYBOARD, TEST_SET, TestError};

const TURKISH_TEST_SUBTYPE: &str = r#"<input-method xmlns:ime="urn:ime">
    <subtype ime:imeSubtypeLocale="tr" ime:imeSubtypeExtraValue="KeyboardLayoutSet=test" />
</input-method>"#;

const KEYBOARD: &str = r#"<Keyboard xmlns:latin="urn:latin">
    <key-style latin:styleName="accented" latin:keyHintLabel="1" latin:moreKeys="á,%" />
    <key-style latin:styleName="letter" latin:parentStyle="accented" latin:additionalMoreKeys="à" />
    <switch>
        <case latin:keyboardLayoutSetElement="symbols|symbolsShifted">
            <Row latin:keyWidth="50%p">
                <Key latin:keySpec="!text/keyspec_currency" />
                <Key latin:keySpec="!icon/space_key|!code/key_space" />
            </Row>
        </case>
        <default>
            <Row latin:keyWidth="25%p">
                <Key latin:keySpec="i" latin:keyStyle="letter" />
                <Key latin:keySpec="i" latin:keyLabelFlags="preserveCase" />
                <Key latin:keySpec="!icon/zwnj_key|&#x200C;" />
            </Row>
        </default>
    </switch>
</Keyboard>"#;

const KEYBOARD_WITH_UNABBREVIATED_ICON: &str = r#"<Keyboard xmlns:latin="urn:latin">
    <Row latin:keyWidth="10%p"><Key latin:keySpec="!icon/zwj_key|&#x200D;" /></Row>
</Keyboard>"#;

const KEYBOARD_WITH_UNNORMALIZED_LETTER: &str = r#"<Keyboard xmlns:latin="urn:latin">
    <Row latin:keyWidth="10%p"><Key latin:keySpec="&#x095F;" latin:moreKeys="&#x095F;" /></Row>
</Keyboard>"#;

const KEYBOARD_WITH_STYLE_CYCLE: &str = r#"<Keyboard xmlns:latin="urn:latin">
    <key-style latin:styleName="first" latin:parentStyle="second" />
    <key-style latin:styleName="second" latin:parentStyle="first" />
    <Row latin:keyWidth="10%p"><Key latin:keySpec="a" latin:keyStyle="first" /></Row>
</Keyboard>"#;

const LAYOUT_SET_WITHOUT_SHIFTED_ELEMENTS: &str = r#"<KeyboardLayoutSet xmlns:latin="urn:latin">
    <Element latin:elementName="alphabet" latin:elementKeyboard="@xml/kbd_test" />
    <Element latin:elementName="symbols" latin:elementKeyboard="@xml/kbd_test" />
    <Element latin:elementName="symbolsShifted" latin:elementKeyboard="@xml/kbd_test" />
</KeyboardLayoutSet>"#;

fn checkout_with(keyboard: &str) -> Result<Checkout, TestError> {
    let checkout = Checkout::new()?;
    checkout.write(METHOD, TURKISH_TEST_SUBTYPE)?;
    checkout.write(TEST_KEYBOARD, keyboard)?;
    Ok(checkout)
}

fn keyboard() -> Result<SubtypeKeyboard, TestError> {
    let (_subtype, keyboard) = checkout_with(KEYBOARD)?.first_keyboard()?;
    Ok(keyboard)
}

fn typed_keys(rows: Rows) -> Vec<Typed> {
    (rows.iter().copied().flatten())
        .filter_map(|slot| match slot.key {
            Some(Key::Typed(typed)) => Some(typed),
            _ => None,
        })
        .collect()
}

fn labels(rows: Rows) -> Vec<&'static str> {
    typed_keys(rows)
        .iter()
        .map(|typed| typed.output.label)
        .collect()
}

fn first_typed_key(rows: Rows) -> Result<Typed, TestError> {
    typed_keys(rows)
        .first()
        .copied()
        .ok_or(TestError::Missing("a typed key"))
}

fn texts(outputs: &[Output]) -> Vec<&'static str> {
    outputs.iter().map(|output| output.text).collect()
}

fn reading_failure(keyboard: &str) -> Result<ReadError, TestError> {
    let checkout = checkout_with(keyboard)?;
    let latinime = checkout.latinime()?;
    let subtype = latinime
        .subtypes()
        .first()
        .ok_or(TestError::Missing("a subtype"))?;
    latinime
        .keyboard(subtype)
        .err()
        .ok_or(TestError::Missing("a failure"))
}

fn innermost_problem(error: &ReadError) -> Option<&Problem> {
    let outermost: &(dyn Error + 'static) = error;
    successors(Some(outermost), |error| (*error).source())
        .filter_map(|error| error.downcast_ref::<Problem>())
        .last()
}

#[test]
fn a_case_holding_for_the_element_gives_its_keys_and_the_default_gives_the_keys_of_the_rest()
-> Result<(), TestError> {
    let keyboard = keyboard()?;
    assert_eq!(labels(keyboard.symbols), ["$"]);
    assert_eq!(labels(keyboard.more_symbols), ["$"]);
    assert_eq!(labels(keyboard.letters.off), ["i", "i", "ZWNJ"]);
    Ok(())
}

#[test]
fn a_shifted_element_titlecases_the_keys_in_the_language_of_the_subtype_unless_they_preserve_case()
-> Result<(), TestError> {
    let keyboard = keyboard()?;
    for shifted in [
        keyboard.letters.automatic,
        keyboard.letters.manual,
        keyboard.letters.locked,
    ] {
        assert_eq!(labels(shifted), ["İ", "i", "ZWNJ"]);
        assert_eq!(texts(first_typed_key(shifted)?.more), ["Á", "À"]);
    }
    Ok(())
}

#[test]
fn a_layout_set_without_shifted_elements_reads_the_shifted_letters_from_the_alphabet_keyboard()
-> Result<(), TestError> {
    let checkout = checkout_with(KEYBOARD)?;
    checkout.write(TEST_SET, LAYOUT_SET_WITHOUT_SHIFTED_ELEMENTS)?;
    let (_subtype, keyboard) = checkout.first_keyboard()?;
    assert_eq!(labels(keyboard.letters.off), ["i", "i", "ZWNJ"]);
    for shifted in [
        keyboard.letters.automatic,
        keyboard.letters.manual,
        keyboard.letters.locked,
    ] {
        assert_eq!(labels(shifted), ["İ", "i", "ZWNJ"]);
    }
    Ok(())
}

#[test]
fn a_key_inherits_what_it_leaves_out_from_its_style_and_the_parents_of_that_style()
-> Result<(), TestError> {
    let letter = first_typed_key(keyboard()?.letters.off)?;
    assert_eq!(letter.hint, Some("1"));
    assert_eq!(texts(letter.more), ["á", "à"]);
    Ok(())
}

#[test]
fn the_variants_of_a_key_leave_out_its_additional_more_keys() -> Result<(), TestError> {
    let letter = first_typed_key(keyboard()?.letters.off)?;
    assert_eq!(texts(letter.variants), ["á"]);
    Ok(())
}

#[test]
fn a_key_types_its_letters_and_more_keys_in_composed_normal_form() -> Result<(), TestError> {
    let (_subtype, keyboard) =
        checkout_with(KEYBOARD_WITH_UNNORMALIZED_LETTER)?.first_keyboard()?;
    let letter = first_typed_key(keyboard.letters.off)?;
    let normalized = "\u{92f}\u{93c}";
    assert_eq!(
        letter.output,
        Output {
            label: normalized,
            text: normalized
        }
    );
    assert_eq!(texts(letter.more), [normalized]);
    Ok(())
}

#[test]
fn an_icon_key_shows_the_abbreviation_of_the_character_it_types() -> Result<(), TestError> {
    let keys = typed_keys(keyboard()?.letters.off);
    let icon = keys.get(2).ok_or(TestError::Missing("the icon key"))?;
    assert_eq!(
        icon.output,
        Output {
            label: "ZWNJ",
            text: "\u{200c}"
        }
    );
    Ok(())
}

#[test]
fn an_icon_key_typing_a_character_without_an_abbreviation_fails() -> Result<(), TestError> {
    let failure = reading_failure(KEYBOARD_WITH_UNABBREVIATED_ICON)?;
    assert!(matches!(
        innermost_problem(&failure),
        Some(Problem::Key(KeyError::IconWithoutAbbreviation { icon, text }))
            if icon == "zwj_key" && text == "\u{200d}"
    ));
    Ok(())
}

#[test]
fn a_key_style_inheriting_from_itself_fails() -> Result<(), TestError> {
    let failure = reading_failure(KEYBOARD_WITH_STYLE_CYCLE)?;
    assert!(matches!(
        innermost_problem(&failure),
        Some(Problem::Style(StyleError::Cycle(_)))
    ));
    Ok(())
}
