// SPDX-License-Identifier: GPL-3.0-only
use std::collections::BTreeMap;

use lavashell_keyboard_layout::Percent;
use roxmltree::Node;
use thiserror::Error;

use super::Problem;
use super::spec::{Width, listed_names, parse_position, parse_width};
use super::vocabulary::{Attribute, KeyCasing, LabelFlag, Tag};
use super::xml::missing;

#[derive(Debug, Error)]
pub enum StyleError {
    #[error("the key style {0} is not defined")]
    Unknown(String),
    #[error("the key style {0} inherits from itself")]
    Cycle(String),
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct KeyAttributes {
    pub spec: Option<String>,
    pub hint: Option<String>,
    pub more_keys: Option<String>,
    pub additional_more_keys: Option<String>,
    pub width: Option<Width>,
    pub x: Option<Percent>,
    pub casing: KeyCasing,
}

impl KeyAttributes {
    fn or(self, fallback: &Self) -> Self {
        Self {
            spec: self.spec.or_else(|| fallback.spec.clone()),
            hint: self.hint.or_else(|| fallback.hint.clone()),
            more_keys: self.more_keys.or_else(|| fallback.more_keys.clone()),
            additional_more_keys: (self.additional_more_keys)
                .or_else(|| fallback.additional_more_keys.clone()),
            width: self.width.or(fallback.width),
            x: self.x.or(fallback.x),
            casing: self.casing.combined_with(fallback.casing),
        }
    }
}

#[derive(Default)]
pub struct Attributes {
    pub key: KeyAttributes,
    pub layout: Option<String>,
    style: Option<String>,
    style_name: Option<String>,
    parent_style: Option<String>,
}

pub fn attributes(node: Node<'_, '_>, element: Tag) -> Result<Attributes, Problem> {
    node.attributes()
        .try_fold(Attributes::default(), |mut read, attribute| {
            let text = attribute.value();
            let value = || Some(text.to_owned());
            match Attribute::of(element, attribute.name())? {
                Attribute::KeyboardLayout => read.layout = value(),
                Attribute::KeyXPos => read.key.x = Some(parse_position(text)?),
                Attribute::KeyWidth => read.key.width = Some(parse_width(text)?),
                Attribute::KeyStyle => read.style = value(),
                Attribute::KeySpec => read.key.spec = value(),
                Attribute::KeyHintLabel => read.key.hint = value(),
                Attribute::KeyLabelFlags => read.key.casing = casing_of(text)?,
                Attribute::MoreKeys => read.key.more_keys = value(),
                Attribute::AdditionalMoreKeys => read.key.additional_more_keys = value(),
                Attribute::StyleName => read.style_name = value(),
                Attribute::ParentStyle => read.parent_style = value(),
                Attribute::AltCode
                | Attribute::BackgroundType
                | Attribute::KeyActionFlags
                | Attribute::KeyHintLabelVerticalAdjustment
                | Attribute::KeyIconDisabled
                | Attribute::VisualInsetsLeft
                | Attribute::VisualInsetsRight => {}
            }
            Ok(read)
        })
}

fn casing_of(flags: &str) -> Result<KeyCasing, Problem> {
    listed_names(flags)?
        .into_iter()
        .try_fold(KeyCasing::FollowsShift, |casing, name| {
            Ok(casing.combined_with(name.parse::<LabelFlag>()?.casing()?))
        })
}

struct Style {
    parent: Option<String>,
    key: KeyAttributes,
}

#[derive(Default)]
pub struct Styles(BTreeMap<String, Style>);

impl Styles {
    pub fn define(&mut self, read: Attributes) -> Result<(), Problem> {
        let name = read
            .style_name
            .ok_or(missing(Tag::KeyStyle.name(), Attribute::StyleName.name()))?;
        let style = Style {
            parent: read.parent_style,
            key: read.key,
        };
        let _earlier_definition = self.0.insert(name, style);
        Ok(())
    }

    pub fn apply(&self, read: Attributes) -> Result<KeyAttributes, StyleError> {
        let mut key = read.key;
        let mut next = read.style;
        let mut applied: Vec<String> = Vec::new();
        while let Some(name) = next.take() {
            if applied.contains(&name) {
                return Err(StyleError::Cycle(name));
            }
            let style = (self.0.get(&name)).ok_or_else(|| StyleError::Unknown(name.clone()))?;
            key = key.or(&style.key);
            next.clone_from(&style.parent);
            applied.push(name);
        }
        Ok(key)
    }
}
