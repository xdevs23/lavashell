// SPDX-License-Identifier: GPL-3.0-only
use super::*;

type Checked = std::result::Result<(), GrammarError>;

#[test]
fn a_string_resource_drops_its_quotes_and_reads_java_escapes() -> Checked {
    assert_eq!(string_resource(r#""\\,,\",\u00e4""#)?, r#"\,,",ä"#);
    assert_eq!(string_resource(r"= \\\\ <")?, r"= \\ <");
    Ok(())
}

#[test]
fn a_text_reference_ends_at_the_first_character_outside_its_name() -> Checked {
    assert_eq!(
        text_pieces(r"\!text/a,!text/morekeys_a2!")?,
        [
            TextPiece::Literal(r"\!"),
            TextPiece::Literal("text/a,"),
            TextPiece::Reference("morekeys_a2"),
            TextPiece::Literal("!"),
        ]
    );
    Ok(())
}

#[test]
fn more_keys_split_at_commas_that_are_not_escaped() -> Checked {
    assert_eq!(more_key_pieces(r"\,,?,,%")?, [r"\,", "?", "", "%"]);
    Ok(())
}

#[test]
fn a_key_spec_reads_its_face_and_what_it_types() -> Checked {
    let label = |text: &str| Face::Label(text.to_owned());
    assert_eq!(
        parse_key_spec(r"\@")?,
        KeySpec {
            face: label("@"),
            output: None
        }
    );
    assert_eq!(
        parse_key_spec("!icon/zwnj_key|\u{200c}")?,
        KeySpec {
            face: Face::Icon("zwnj_key".to_owned()),
            output: Some(Output::Text("\u{200c}".to_owned()))
        }
    );
    assert_eq!(
        parse_key_spec("?123|!code/key_switch_alpha_symbol")?,
        KeySpec {
            face: label("?123"),
            output: Some(Output::Code("key_switch_alpha_symbol".to_owned()))
        }
    );
    assert_eq!(
        parse_more_key("!autoColumnOrder!8")?,
        MoreKeyEntry::PopupArrangement
    );
    assert_eq!(
        parse_key_spec("|")?,
        KeySpec {
            face: label("|"),
            output: None
        }
    );
    assert!(parse_key_spec("a|").is_err());
    Ok(())
}

#[test]
fn a_hint_label_reads_its_escapes() -> Checked {
    assert_eq!(parse_hint_label(r"\#")?, "#");
    assert_eq!(parse_hint_label("2 ц")?, "2 ц");
    assert_eq!(parse_hint_label("")?, "");
    Ok(())
}

#[test]
fn a_position_counts_from_the_right_edge_when_negative() -> Checked {
    let from_right = parse_position("-15%p")?;
    assert!(from_right.is_negative());
    assert_eq!(Percent::WHOLE + from_right, Percent::from_percent(85));
    Ok(())
}

#[test]
fn a_width_is_exact_to_four_decimals_or_reading_it_fails() -> Checked {
    assert_eq!(
        parse_width("9.091%p")?,
        Width::Share(Percent::from_ten_thousandths(90_910))
    );
    assert_eq!(
        parse_width("8.3333%p")?,
        Width::Share(Percent::from_ten_thousandths(83_333))
    );
    assert_eq!(parse_width("fillRight")?, Width::FillRight);
    assert!(parse_width("8.33333%p").is_err());
    assert!(parse_width("@fraction/config_emoji_keyboard_key_width").is_err());
    Ok(())
}

#[test]
fn listed_names_split_at_each_bar() -> Checked {
    assert_eq!(
        listed_names("alphabet|alphabetManualShifted")?,
        ["alphabet", "alphabetManualShifted"]
    );
    assert!(listed_names("").is_err());
    Ok(())
}

#[test]
fn an_extra_value_selects_the_layout_set_of_its_subtype() -> Checked {
    assert_eq!(
        extra_value("AsciiCapable,KeyboardLayoutSet=nordic,EmojiCapable")?,
        ExtraValue {
            keyboard_layout_set: Some("nordic")
        }
    );
    assert_eq!(
        extra_value("AsciiCapable")?,
        ExtraValue {
            keyboard_layout_set: None
        }
    );
    assert_eq!(
        extra_value("")?,
        ExtraValue {
            keyboard_layout_set: None
        }
    );
    Ok(())
}

#[test]
fn a_subtype_key_splits_into_locale_and_extra_value_at_the_first_colon() -> Checked {
    assert_eq!(
        locale_and_extra_value("en_US:AsciiCapable,EmojiCapable")?,
        LocaleAndExtraValue {
            locale_code: "en_US",
            extra_value: "AsciiCapable,EmojiCapable"
        }
    );
    assert!(locale_and_extra_value("en_US").is_err());
    Ok(())
}
