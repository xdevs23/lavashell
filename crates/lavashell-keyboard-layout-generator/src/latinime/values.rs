// SPDX-License-Identifier: GPL-3.0-only
use std::collections::BTreeMap;
use std::path::Path;

use roxmltree::Node;
use thiserror::Error;

use super::spec::{LocaleAndExtraValue, locale_and_extra_value};
use super::xml::{named, read_xml, required, text};
use super::{Problem, ReadError};

const PREDEFINED_LAYOUTS: &str = "predefined_layouts";
const PREDEFINED_LAYOUT_NAMES: &str = "predefined_layout_display_names";
const DISPLAYED_IN_ROOT_LOCALE: &str = "subtype_locale_displayed_in_root_locale";
const NAME_IN_ROOT_LOCALE: &str = "subtype_in_root_locale_";
const LAYOUT_SET_OVERRIDES: &str = "locale_and_extra_value_to_keyboard_layout_set_map";

#[derive(Debug, Error)]
pub enum ValuesError {
    #[error("the resource {0} is missing")]
    MissingResource(String),
    #[error("the arrays {sets} and {names} differ in length")]
    UnpairedArrays {
        sets: &'static str,
        names: &'static str,
    },
    #[error("the array {0} does not pair each key with a value")]
    UnpairedArray(&'static str),
}

struct PredefinedLayout {
    layout_set: String,
    name: String,
}

struct LayoutSetOverride {
    locale_code: String,
    extra_value: String,
    layout_set: String,
}

pub struct Values {
    predefined_layouts: Vec<PredefinedLayout>,
    root_locale_names: BTreeMap<String, String>,
    layout_set_overrides: Vec<LayoutSetOverride>,
}

struct Resources {
    strings: BTreeMap<String, String>,
    arrays: BTreeMap<String, Vec<String>>,
}

impl Resources {
    fn of(resources: Node<'_, '_>) -> Result<Self, Problem> {
        let strings = named(resources, "string")
            .map(|string| {
                Ok((
                    required(string, "string", "name")?.to_owned(),
                    text(string).to_owned(),
                ))
            })
            .collect::<Result<_, Problem>>()?;
        let arrays = named(resources, "string-array")
            .map(|array| {
                let items = named(array, "item")
                    .map(|item| text(item).to_owned())
                    .collect();
                Ok((required(array, "string-array", "name")?.to_owned(), items))
            })
            .collect::<Result<_, Problem>>()?;
        Ok(Self { strings, arrays })
    }

    fn string(&self, name: &str) -> Result<&str, ValuesError> {
        (self.strings.get(name))
            .map(String::as_str)
            .ok_or_else(|| ValuesError::MissingResource(name.to_owned()))
    }

    fn array(&self, name: &str) -> Result<&[String], ValuesError> {
        (self.arrays.get(name))
            .map(Vec::as_slice)
            .ok_or_else(|| ValuesError::MissingResource(name.to_owned()))
    }
}

impl Values {
    pub fn read(file: &Path) -> Result<Self, ReadError> {
        read_xml(file, |node| {
            let resources = Resources::of(node)?;
            Ok(Self {
                predefined_layouts: predefined_layouts(&resources)?,
                root_locale_names: root_locale_names(&resources)?,
                layout_set_overrides: layout_set_overrides(&resources)?,
            })
        })
    }

    pub fn predefined_name(&self, layout_set: &str) -> Option<&str> {
        (self.predefined_layouts.iter())
            .find(|predefined| predefined.layout_set == layout_set)
            .map(|predefined| predefined.name.as_str())
    }

    pub fn root_locale_name(&self, locale_code: &str) -> Option<&str> {
        self.root_locale_names.get(locale_code).map(String::as_str)
    }

    pub fn layout_set_override(&self, locale_code: &str, extra_value: &str) -> Option<&str> {
        (self.layout_set_overrides.iter())
            .find(|listed| listed.locale_code == locale_code && listed.extra_value == extra_value)
            .map(|listed| listed.layout_set.as_str())
    }
}

fn predefined_layouts(resources: &Resources) -> Result<Vec<PredefinedLayout>, ValuesError> {
    let sets = resources.array(PREDEFINED_LAYOUTS)?;
    let names = resources.array(PREDEFINED_LAYOUT_NAMES)?;
    if sets.len() != names.len() {
        return Err(ValuesError::UnpairedArrays {
            sets: PREDEFINED_LAYOUTS,
            names: PREDEFINED_LAYOUT_NAMES,
        });
    }
    Ok((sets.iter().zip(names))
        .map(|(layout_set, name)| PredefinedLayout {
            layout_set: layout_set.clone(),
            name: name.clone(),
        })
        .collect())
}

fn root_locale_names(resources: &Resources) -> Result<BTreeMap<String, String>, ValuesError> {
    (resources.array(DISPLAYED_IN_ROOT_LOCALE)?.iter())
        .map(|locale_code| {
            let name = resources.string(&format!("{NAME_IN_ROOT_LOCALE}{locale_code}"))?;
            Ok((locale_code.clone(), name.to_owned()))
        })
        .collect()
}

fn layout_set_overrides(resources: &Resources) -> Result<Vec<LayoutSetOverride>, Problem> {
    let (pairs, []) = resources.array(LAYOUT_SET_OVERRIDES)?.as_chunks::<2>() else {
        return Err(ValuesError::UnpairedArray(LAYOUT_SET_OVERRIDES).into());
    };
    (pairs.iter())
        .map(|[subtype, layout_set]| {
            let LocaleAndExtraValue {
                locale_code,
                extra_value,
            } = locale_and_extra_value(subtype)?;
            Ok(LayoutSetOverride {
                locale_code: locale_code.to_owned(),
                extra_value: extra_value.to_owned(),
                layout_set: layout_set.clone(),
            })
        })
        .collect()
}
