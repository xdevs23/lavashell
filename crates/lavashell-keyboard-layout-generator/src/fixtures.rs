// SPDX-License-Identifier: GPL-3.0-only
use std::fs;
use std::io;
use std::path::Path;

use tempfile::TempDir;
use thiserror::Error;

use crate::abbreviations::{Abbreviations, AbbreviationsError};
use crate::languages::LanguageError;
use crate::latinime::{LatinIme, Problem, ReadError, Subtype, SubtypeKeyboard};
use crate::shipping::ShippingError;

pub const VALUES: &str = "java/res/values/donottranslate.xml";
pub const METHOD: &str = "java/res/xml/method.xml";
pub const TEST_SET: &str = "java/res/xml/keyboard_layout_set_test.xml";
pub const TEST_KEYBOARD: &str = "java/res/xml/kbd_test.xml";
pub const DEFAULT_TEXTS: &str = "tools/make-keyboard-text/res/values/donottranslate-more-keys.xml";

const NAME_ALIASES: &str = "# fixture\n200C;ZWNJ;abbreviation\n200D;ZERO WIDTH JOINER;alternate\n";

const DEFAULT_VALUES: &str = r#"<resources>
    <string-array name="predefined_layouts"><item>qwerty</item></string-array>
    <string-array name="predefined_layout_display_names"><item>QWERTY</item></string-array>
    <string-array name="subtype_locale_displayed_in_root_locale"><item>hi_ZZ</item></string-array>
    <string name="subtype_in_root_locale_hi_ZZ">Hinglish</string>
    <string-array name="locale_and_extra_value_to_keyboard_layout_set_map">
        <item>de:AsciiCapable</item><item>qwertz</item>
    </string-array>
</resources>"#;

pub const TEST_LAYOUT_SET: &str = r#"<KeyboardLayoutSet xmlns:latin="urn:latin">
    <Element latin:elementName="alphabet" latin:elementKeyboard="@xml/kbd_test" />
    <Element latin:elementName="alphabetAutomaticShifted" latin:elementKeyboard="@xml/kbd_test" />
    <Element latin:elementName="alphabetManualShifted" latin:elementKeyboard="@xml/kbd_test" />
    <Element latin:elementName="alphabetShiftLocked" latin:elementKeyboard="@xml/kbd_test" />
    <Element latin:elementName="symbols" latin:elementKeyboard="@xml/kbd_test" />
    <Element latin:elementName="symbolsShifted" latin:elementKeyboard="@xml/kbd_test" />
</KeyboardLayoutSet>"#;

const DEFAULT_TABLE: &str = r#"<resources><string name="keyspec_currency">$</string></resources>"#;

#[derive(Debug, Error)]
pub enum TestError {
    #[error("the fixture cannot be written")]
    Write(#[from] io::Error),
    #[error(transparent)]
    Abbreviations(#[from] AbbreviationsError),
    #[error(transparent)]
    Read(#[from] ReadError),
    #[error(transparent)]
    Problem(#[from] Problem),
    #[error(transparent)]
    Shipping(#[from] ShippingError),
    #[error(transparent)]
    Language(#[from] LanguageError),
    #[error("the fixture lacks {0}")]
    Missing(&'static str),
}

pub struct Checkout {
    directory: TempDir,
    pub abbreviations: Abbreviations,
}

impl Checkout {
    pub fn new() -> Result<Self, TestError> {
        let directory = TempDir::new()?;
        let aliases = directory.path().join("NameAliases.txt");
        fs::write(&aliases, NAME_ALIASES)?;
        let checkout = Self {
            abbreviations: Abbreviations::read(&aliases)?,
            directory,
        };
        checkout.write(VALUES, DEFAULT_VALUES)?;
        checkout.write(TEST_SET, TEST_LAYOUT_SET)?;
        checkout.write(DEFAULT_TEXTS, DEFAULT_TABLE)?;
        Ok(checkout)
    }

    pub fn root(&self) -> &Path {
        self.directory.path()
    }

    pub fn write(&self, path: &str, contents: &str) -> Result<(), TestError> {
        let file = self.root().join(path);
        if let Some(parent) = file.parent() {
            fs::create_dir_all(parent)?;
        }
        Ok(fs::write(file, contents)?)
    }

    pub fn latinime(&self) -> Result<LatinIme<'_>, TestError> {
        Ok(LatinIme::read(self.root(), &self.abbreviations)?)
    }

    pub fn first_keyboard(&self) -> Result<(Subtype, SubtypeKeyboard), TestError> {
        let latinime = self.latinime()?;
        let subtype =
            (latinime.subtypes().first().cloned()).ok_or(TestError::Missing("a subtype"))?;
        let keyboard = latinime.keyboard(&subtype)?;
        Ok((subtype, keyboard))
    }
}
