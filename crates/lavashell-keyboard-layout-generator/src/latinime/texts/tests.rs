// SPDX-License-Identifier: GPL-3.0-only
use super::*;
use crate::fixtures::{Checkout, TestError};
use icu_locale_core::langid;

const TABLES: &str = "tools/make-keyboard-text/res";

fn tables(checkout: &Checkout) -> Result<TextTables, TestError> {
    checkout.write(
        "tools/make-keyboard-text/res/values-ta/donottranslate-more-keys.xml",
        r#"<resources>
            <string name="keyspec_currency">x</string>
            <string name="greeting">!text/keyspec_currency y</string>
        </resources>"#,
    )?;
    checkout.write(
        "tools/make-keyboard-text/res/values-ta-rLK/donottranslate-more-keys.xml",
        r#"<resources>
            <string name="keyspec_currency">රු</string>
            <string name="first">!text/second</string>
            <string name="second">!text/first</string>
        </resources>"#,
    )?;
    Ok(TextTables::read(checkout.root().join(TABLES))?)
}

#[test]
fn a_regional_table_comes_before_the_table_of_the_language_and_the_default() -> Result<(), TestError>
{
    let checkout = Checkout::new()?;
    let tables = tables(&checkout)?;
    let sri_lanka = tables.of(&langid!("ta-LK"))?;
    assert_eq!(sri_lanka.resolve("!text/keyspec_currency")?, "රු");
    let singapore = tables.of(&langid!("ta-SG"))?;
    assert_eq!(singapore.resolve("!text/greeting")?, "x y");
    let english = tables.of(&langid!("en-US"))?;
    assert_eq!(english.resolve("!text/keyspec_currency")?, "$");
    Ok(())
}

#[test]
fn a_text_referring_back_to_itself_fails() -> Result<(), TestError> {
    let checkout = Checkout::new()?;
    let tables = tables(&checkout)?;
    let sri_lanka = tables.of(&langid!("ta-LK"))?;
    assert!(matches!(
        sri_lanka.resolve("!text/first"),
        Err(Problem::Text(TextError::Cycle(name))) if name == "first"
    ));
    assert!(matches!(
        sri_lanka.resolve("!text/greeting"),
        Err(Problem::Text(TextError::Missing(name))) if name == "greeting"
    ));
    Ok(())
}
