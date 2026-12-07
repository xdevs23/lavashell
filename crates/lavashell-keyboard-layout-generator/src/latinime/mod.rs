// SPDX-License-Identifier: GPL-3.0-only
mod environment;
mod interpreter;
mod keys;
mod row;
mod spec;
mod styles;
mod subtypes;
mod texts;
mod values;
mod vocabulary;
mod xml;

use std::io;
use std::path::{Path, PathBuf};

use lavashell_keyboard_layout::{Letters, Rows};
use thiserror::Error;

use crate::abbreviations::Abbreviations;
use environment::{ConditionError, Environment};
use interpreter::{KeyboardError, read_keyboard};
use keys::{KeyError, KeyReader};
use row::RowError;
use spec::GrammarError;
use styles::StyleError;
pub use subtypes::Subtype;
use subtypes::{SubtypeError, read_subtypes};
use texts::{TextError, TextTables, Texts};
use values::{Values, ValuesError};
use vocabulary::{LayoutSetElement, UnknownName, UnsupportedLabelFlag};
use xml::{MissingAttribute, attribute, elements, read_xml, required};

#[derive(Debug, Error)]
#[error("cannot read {} of LatinIME", .file.display())]
pub struct ReadError {
    file: PathBuf,
    #[source]
    problem: Problem,
}

#[derive(Debug, Error)]
pub enum Problem {
    #[error("the file cannot be read")]
    Read(#[source] io::Error),
    #[error("the file is not valid XML")]
    Xml(#[source] roxmltree::Error),
    #[error("an included file cannot be read")]
    Included(#[source] Box<ReadError>),
    #[error(transparent)]
    Attribute(#[from] MissingAttribute),
    #[error(transparent)]
    Grammar(#[from] GrammarError),
    #[error(transparent)]
    Values(#[from] ValuesError),
    #[error(transparent)]
    Subtype(#[from] SubtypeError),
    #[error(transparent)]
    Text(#[from] TextError),
    #[error(transparent)]
    Name(#[from] UnknownName),
    #[error(transparent)]
    LabelFlag(#[from] UnsupportedLabelFlag),
    #[error(transparent)]
    Condition(#[from] ConditionError),
    #[error(transparent)]
    Style(#[from] StyleError),
    #[error(transparent)]
    Row(#[from] RowError),
    #[error(transparent)]
    Key(#[from] KeyError),
    #[error(transparent)]
    Keyboard(#[from] KeyboardError),
    #[error("the layout set {set} does not contain the {element} keyboard")]
    NoKeyboard { set: String, element: &'static str },
}

impl Problem {
    fn in_file(self, file: &Path) -> ReadError {
        ReadError {
            file: file.to_path_buf(),
            problem: self,
        }
    }
}

#[derive(Debug, PartialEq, Eq)]
pub struct SubtypeKeyboard {
    pub letters: Letters,
    pub symbols: Rows,
    pub more_symbols: Rows,
}

pub struct LatinIme<'a> {
    xml: PathBuf,
    values: Values,
    texts: TextTables,
    subtypes: Vec<Subtype>,
    abbreviations: &'a Abbreviations,
}

impl<'a> LatinIme<'a> {
    pub fn read(root: &Path, abbreviations: &'a Abbreviations) -> Result<Self, ReadError> {
        let xml = root.join("java/res/xml");
        let values = Values::read(&root.join("java/res/values/donottranslate.xml"))?;
        let subtypes = read_subtypes(&xml.join("method.xml"), &values)?;
        Ok(Self {
            texts: TextTables::read(root.join("tools/make-keyboard-text/res"))?,
            xml,
            values,
            subtypes,
            abbreviations,
        })
    }

    pub fn subtypes(&self) -> &[Subtype] {
        &self.subtypes
    }

    pub fn predefined_name(&self, layout_set: &str) -> Option<&str> {
        self.values.predefined_name(layout_set)
    }

    pub fn keyboard(&self, subtype: &Subtype) -> Result<SubtypeKeyboard, ReadError> {
        let set_file = (self.xml).join(format!("keyboard_layout_set_{}.xml", subtype.layout_set));
        let texts = self.texts.of(&subtype.locale)?;
        let keyboards = read_xml(&set_file, |set| {
            (elements(set))
                .filter_map(|element| {
                    let name = attribute(element, "elementName")?;
                    Some(
                        required(element, "Element", "elementKeyboard")
                            .map(|keyboard| (name.to_owned(), keyboard.to_owned())),
                    )
                })
                .collect::<Result<Vec<_>, _>>()
                .map_err(Problem::from)
        })?;
        let keyboard_of = |element: LayoutSetElement| {
            (keyboards.iter())
                .find(|(name, _)| name == element.name())
                .map(|(_, keyboard)| keyboard)
        };
        let read = |element: LayoutSetElement| -> Result<Rows, ReadError> {
            let keyboard = keyboard_of(element)
                .or_else(|| element.replacement_when_missing().and_then(keyboard_of))
                .ok_or_else(|| {
                    Problem::NoKeyboard {
                        set: subtype.layout_set.clone(),
                        element: element.name(),
                    }
                    .in_file(&set_file)
                })?;
            self.read_element(subtype, element, &texts, keyboard)
        };
        Ok(SubtypeKeyboard {
            letters: Letters {
                off: read(LayoutSetElement::Alphabet)?,
                automatic: read(LayoutSetElement::AlphabetAutomaticShifted)?,
                manual: read(LayoutSetElement::AlphabetManualShifted)?,
                locked: read(LayoutSetElement::AlphabetShiftLocked)?,
            },
            symbols: read(LayoutSetElement::Symbols)?,
            more_symbols: read(LayoutSetElement::SymbolsShifted)?,
        })
    }

    fn read_element(
        &self,
        subtype: &Subtype,
        element: LayoutSetElement,
        texts: &Texts<'_>,
        keyboard: &str,
    ) -> Result<Rows, ReadError> {
        let environment = Environment::new(element, subtype);
        let keys = KeyReader {
            page: element.page(),
            upcase_for: element.upcases().then_some(&subtype.locale),
            texts,
            abbreviations: self.abbreviations,
        };
        read_keyboard(&self.xml, keyboard, &environment, &keys)
    }
}

#[cfg(test)]
mod tests;
