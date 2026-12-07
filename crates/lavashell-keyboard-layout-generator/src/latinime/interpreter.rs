// SPDX-License-Identifier: GPL-3.0-only
use std::path::{Path, PathBuf};

use lavashell_keyboard_layout::{Rows, Slot};
use roxmltree::Node;
use thiserror::Error;

use super::environment::{Environment, Evaluation};
use super::keys::KeyReader;
use super::row::Row;
use super::styles::{KeyAttributes, Styles, attributes};
use super::vocabulary::{Attribute, Tag};
use super::xml::{elements, missing, read_xml};
use super::{Problem, ReadError};

#[derive(Debug, Error)]
pub enum KeyboardError {
    #[error("a <Row> stands inside another")]
    NestedRow,
    #[error("a key stands outside every <Row>")]
    KeyOutsideRow,
    #[error("<{0}> stands inside <switch>, where only <case> and <default> belong")]
    NotACase(String),
    #[error("<{0}> stands outside a <switch>")]
    CaseOutsideSwitch(String),
    #[error("{0} does not point to a file of the xml resources")]
    NotXmlReference(String),
}

pub struct Interpreter<'a> {
    xml: &'a Path,
    environment: &'a Environment<'a>,
    keys: &'a KeyReader<'a>,
    styles: Styles,
    rows: Vec<&'static [Slot]>,
    row: Option<Row>,
}

pub fn xml_file(xml: &Path, reference: &str) -> Result<PathBuf, KeyboardError> {
    (reference.strip_prefix("@xml/"))
        .map(|name| xml.join(format!("{name}.xml")))
        .ok_or_else(|| KeyboardError::NotXmlReference(reference.to_owned()))
}

pub fn read_keyboard(
    xml: &Path,
    keyboard: &str,
    environment: &Environment<'_>,
    keys: &KeyReader<'_>,
) -> Result<Rows, ReadError> {
    let mut interpreter = Interpreter {
        xml,
        environment,
        keys,
        styles: Styles::default(),
        rows: Vec::new(),
        row: None,
    };
    let file = xml_file(xml, keyboard).map_err(|error| Problem::from(error).in_file(xml))?;
    read_xml(&file, |root| interpreter.node(root))?;
    Ok(interpreter.rows.leak())
}

impl Interpreter<'_> {
    fn node(&mut self, node: Node<'_, '_>) -> Result<(), Problem> {
        match node.tag_name().name().parse::<Tag>()? {
            Tag::Keyboard | Tag::Merge => self.children(node),
            Tag::Include => self.include(node),
            Tag::Row => self.row(node),
            Tag::Key => self.key(node),
            Tag::Spacer => self.spacer(node),
            Tag::Switch => self.switch(node),
            Tag::KeyStyle => self.styles.define(attributes(node, Tag::KeyStyle)?),
            Tag::Case | Tag::Default => {
                Err(KeyboardError::CaseOutsideSwitch(node.tag_name().name().to_owned()).into())
            }
        }
    }

    fn children(&mut self, node: Node<'_, '_>) -> Result<(), Problem> {
        elements(node).try_for_each(|child| self.node(child))
    }

    fn open_row(&mut self) -> Result<&mut Row, KeyboardError> {
        self.row.as_mut().ok_or(KeyboardError::KeyOutsideRow)
    }

    fn include(&mut self, node: Node<'_, '_>) -> Result<(), Problem> {
        let read = attributes(node, Tag::Include)?;
        let layout = read.layout.ok_or(missing(
            Tag::Include.name(),
            Attribute::KeyboardLayout.name(),
        ))?;
        let file = xml_file(self.xml, &layout)?;
        let entered = (self.row.as_mut())
            .map(|row| row.enter_include(read.key.x, read.key.width, read.key.casing))
            .transpose()?;
        read_xml(&file, |root| self.node(root))
            .map_err(|error| Problem::Included(Box::new(error)))?;
        if let (Some(row), Some(entered)) = (self.row.as_mut(), entered) {
            row.leave_include(entered);
        }
        Ok(())
    }

    fn row(&mut self, node: Node<'_, '_>) -> Result<(), Problem> {
        if self.row.is_some() {
            return Err(KeyboardError::NestedRow.into());
        }
        let read = attributes(node, Tag::Row)?.key;
        self.row = Some(Row::new(read.width, read.casing)?);
        self.children(node)?;
        if let Some(row) = self.row.take() {
            self.rows.push(row.finish()?.leak());
        }
        Ok(())
    }

    fn key(&mut self, node: Node<'_, '_>) -> Result<(), Problem> {
        let row_casing = self.open_row()?.casing();
        let read = self.styles.apply(attributes(node, Tag::Key)?)?;
        let read = KeyAttributes {
            casing: read.casing.combined_with(row_casing),
            ..read
        };
        let key = self.keys.key(&read)?;
        Ok(self.open_row()?.push(Some(key), read.x, read.width)?)
    }

    fn spacer(&mut self, node: Node<'_, '_>) -> Result<(), Problem> {
        let read = attributes(node, Tag::Spacer)?.key;
        Ok(self.open_row()?.push(None, read.x, read.width)?)
    }

    fn switch(&mut self, node: Node<'_, '_>) -> Result<(), Problem> {
        for child in elements(node) {
            match child.tag_name().name().parse::<Tag>()? {
                Tag::Case if self.evaluate(child)? == Evaluation::Fails => {}
                Tag::Case | Tag::Default => return self.children(child),
                _ => return Err(KeyboardError::NotACase(child.tag_name().name().to_owned()).into()),
            }
        }
        Ok(())
    }

    fn evaluate(&self, case: Node<'_, '_>) -> Result<Evaluation, Problem> {
        for attribute in case.attributes() {
            let condition = attribute.name().parse()?;
            if self.environment.evaluate(condition, attribute.value())? == Evaluation::Fails {
                return Ok(Evaluation::Fails);
            }
        }
        Ok(Evaluation::Holds)
    }
}
