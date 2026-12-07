// SPDX-License-Identifier: GPL-3.0-only
use std::iter::repeat_n;

use lavashell_keyboard_layout::{Key, Output, Percent, Slot};

use super::{labels, typed_keys};
use crate::fixtures::{Checkout, METHOD, TEST_KEYBOARD, TestError};
use crate::latinime::SubtypeKeyboard;

const HEBREW_SUBTYPE: &str = r#"<input-method xmlns:ime="urn:ime">
    <subtype ime:imeSubtypeLocale="iw" ime:imeSubtypeExtraValue="KeyboardLayoutSet=test" />
</input-method>"#;

const HEBREW_TABLE: &str = "tools/make-keyboard-text/res/values-iw/donottranslate-more-keys.xml";

const MIRRORED_BRACKETS: &str = r#"<resources>
    <string name="keyspec_left_parenthesis">(|)</string>
    <string name="keyspec_right_parenthesis">)|(</string>
    <string name="keyspec_less_than">&lt;|&gt;</string>
</resources>"#;

const KEYBOARD: &str = r#"<Keyboard xmlns:latin="urn:latin">
    <switch>
        <case latin:keyboardLayoutSetElement="symbols|symbolsShifted">
            <Row latin:keyWidth="50%p">
                <Key latin:keySpec="!text/keyspec_left_parenthesis"
                    latin:moreKeys="!fixedColumnOrder!2,!text/keyspec_less_than,[|]" />
                <Key latin:keySpec="!text/keyspec_right_parenthesis" />
            </Row>
        </case>
        <default>
            <Row latin:keyWidth="9.091%p" latin:keyLabelFlags="fontNormal">
                <switch>
                    <case latin:languageCode="iw"><Key latin:keySpec="&#x05D0;" /></case>
                    <default><Key latin:keySpec="a" /></default>
                </switch>
                <switch>
                    <case latin:languageCode="he"><Key latin:keySpec="b" /></case>
                    <default><Key latin:keySpec="&#x05D1;" /></default>
                </switch>
                <Key latin:keySpec="&#x0644;"
                    latin:moreKeys="&#xFEFB;|&#x0644;&#x0627;,&#x0647;&#x200D;" />
                <Key latin:keySpec="." latin:keyHintLabel="&#x064B;"
                    latin:keyLabelFlags="hasPopupHint|hasShiftedLetterHint"
                    latin:moreKeys="!fixedColumnOrder!1,&#x20;&#x064B;|&#x064B;" />
                <Key latin:keySpec="!icon/zwnj_key|&#x200C;" />
                <Key latin:keySpec="!icon/delete_key|!code/key_delete"
                    latin:keyXPos="70%p" latin:keyWidth="fillRight" />
            </Row>
        </default>
    </switch>
</Keyboard>"#;

fn hebrew_keyboard() -> Result<SubtypeKeyboard, TestError> {
    let checkout = Checkout::new()?;
    checkout.write(METHOD, HEBREW_SUBTYPE)?;
    checkout.write(TEST_KEYBOARD, KEYBOARD)?;
    checkout.write(HEBREW_TABLE, MIRRORED_BRACKETS)?;
    checkout.first_keyboard()
}

fn output(label: &'static str, text: &'static str) -> Output {
    Output { label, text }
}

#[test]
fn a_case_holds_for_the_language_code_latinime_gives_a_hebrew_subtype_and_not_for_the_current_one()
-> Result<(), TestError> {
    let letters = labels(hebrew_keyboard()?.letters.off);
    assert_eq!(&letters[..2], ["\u{5d0}", "\u{5d1}"]);
    Ok(())
}

#[test]
fn keys_of_a_right_to_left_row_keep_the_order_and_the_places_written_from_its_left_edge()
-> Result<(), TestError> {
    let keyboard = hebrew_keyboard()?;
    let row: Vec<(Option<&str>, Percent)> = (keyboard.letters.off.iter().copied().flatten())
        .map(|slot: &Slot| (slot.key.and_then(Key::typed_text), slot.span))
        .collect();
    let letter = Percent::from_ten_thousandths(90_910);
    assert_eq!(
        row,
        [
            (Some("\u{5d0}"), letter),
            (Some("\u{5d1}"), letter),
            (Some("\u{644}"), letter),
            (Some("."), letter),
            (Some("\u{200c}"), letter),
            (None, Percent::from_percent(70) - repeat_n(letter, 5).sum()),
            (None, Percent::from_percent(30)),
        ]
    );
    let delete = keyboard.letters.off[0].last().and_then(|slot| slot.key);
    assert_eq!(delete, Some(Key::Delete));
    Ok(())
}

#[test]
fn a_mirrored_bracket_shows_one_bracket_and_types_its_mirror_image() -> Result<(), TestError> {
    let keys = typed_keys(hebrew_keyboard()?.symbols);
    let outputs: Vec<Output> = keys.iter().map(|typed| typed.output).collect();
    assert_eq!(outputs, [output("(", ")"), output(")", "(")]);
    assert_eq!(keys[0].more, [output("<", ">"), output("[", "]")]);
    Ok(())
}

#[test]
fn ligatures_joiners_and_lone_marks_show_their_label_and_type_their_letters()
-> Result<(), TestError> {
    let keys = typed_keys(hebrew_keyboard()?.letters.off);
    assert_eq!(
        keys[2].more,
        [
            output("\u{fefb}", "\u{644}\u{627}"),
            output("\u{647}\u{200d}", "\u{647}\u{200d}"),
        ]
    );
    assert_eq!(keys[3].hint, Some("\u{64b}"));
    assert_eq!(keys[3].more, [output(" \u{64b}", "\u{64b}")]);
    assert_eq!(keys[4].output, output("ZWNJ", "\u{200c}"));
    Ok(())
}

#[test]
fn the_shifted_letters_of_a_script_without_case_are_its_unshifted_letters() -> Result<(), TestError>
{
    let keyboard = hebrew_keyboard()?;
    for shifted in [
        keyboard.letters.automatic,
        keyboard.letters.manual,
        keyboard.letters.locked,
    ] {
        assert_eq!(shifted, keyboard.letters.off);
    }
    Ok(())
}
