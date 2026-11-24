// SPDX-License-Identifier: GPL-3.0-only
use super::*;
use crate::fixtures::{Checkout, METHOD, TestError, VALUES};
use icu_locale_core::langid;

const SUBTYPES: &str = r#"<input-method xmlns:ime="urn:ime">
    <subtype ime:imeSubtypeLocale="de" ime:imeSubtypeExtraValue="AsciiCapable" />
    <subtype ime:imeSubtypeLocale="de" ime:imeSubtypeExtraValue="KeyboardLayoutSet=dvorak,AsciiCapable" />
    <subtype ime:imeSubtypeLocale="en_GB" />
    <subtype ime:imeSubtypeLocale="hi_ZZ" ime:imeSubtypeExtraValue="KeyboardLayoutSet=qwerty" />
</input-method>"#;

fn subtypes(checkout: &Checkout) -> Result<Vec<Subtype>, TestError> {
    checkout.write(METHOD, SUBTYPES)?;
    let values = Values::read(&checkout.root().join(VALUES))?;
    Ok(read_subtypes(&checkout.root().join(METHOD), &values)?)
}

#[test]
fn a_subtype_reads_its_layout_set_from_its_extra_value_then_from_the_overrides_then_qwerty()
-> Result<(), TestError> {
    let checkout = Checkout::new()?;
    let layout_sets: Vec<String> = (subtypes(&checkout)?.into_iter())
        .map(|subtype| subtype.layout_set)
        .collect();
    assert_eq!(layout_sets, ["qwertz", "dvorak", "qwerty", "qwerty"]);
    Ok(())
}

#[test]
fn a_subtype_listed_for_the_root_locale_carries_the_name_given_there() -> Result<(), TestError> {
    let checkout = Checkout::new()?;
    let names: Vec<Option<String>> = (subtypes(&checkout)?.into_iter())
        .map(|subtype| subtype.root_locale_name)
        .collect();
    assert_eq!(names, [None, None, None, Some("Hinglish".to_owned())]);
    Ok(())
}

#[test]
fn a_latinime_locale_code_joins_language_and_region_with_an_underscore() -> Result<(), SubtypeError>
{
    assert_eq!(latinime_locale("en_GB")?, langid!("en-GB"));
    assert_eq!(latinime_locale("hi_ZZ")?, langid!("hi-ZZ"));
    Ok(())
}

#[test]
fn a_latinime_locale_code_naming_a_script_fails() {
    assert!(matches!(
        latinime_locale("sr_Latn"),
        Err(SubtypeError::LocaleParts(code)) if code == "sr_Latn"
    ));
}
