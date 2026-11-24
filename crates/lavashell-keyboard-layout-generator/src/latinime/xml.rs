// SPDX-License-Identifier: GPL-3.0-only
use std::fs;
use std::path::Path;

use roxmltree::Node;
use thiserror::Error;

use super::{Problem, ReadError};

#[derive(Debug, Error)]
#[error("<{element}> is missing {attribute}")]
pub struct MissingAttribute {
    element: &'static str,
    attribute: &'static str,
}

pub fn read_xml<T>(
    file: &Path,
    read: impl FnOnce(Node<'_, '_>) -> Result<T, Problem>,
) -> Result<T, ReadError> {
    let text = fs::read_to_string(file).map_err(|source| Problem::Read(source).in_file(file))?;
    let document =
        roxmltree::Document::parse(&text).map_err(|source| Problem::Xml(source).in_file(file))?;
    read(document.root_element()).map_err(|problem| problem.in_file(file))
}

pub fn attribute<'a>(node: Node<'a, '_>, name: &str) -> Option<&'a str> {
    (node.attributes())
        .find(|attribute| attribute.name() == name)
        .map(|attribute| attribute.value())
}

pub fn required<'a>(
    node: Node<'a, '_>,
    element: &'static str,
    name: &'static str,
) -> Result<&'a str, MissingAttribute> {
    attribute(node, name).ok_or(MissingAttribute {
        element,
        attribute: name,
    })
}

pub fn missing(element: &'static str, attribute: &'static str) -> MissingAttribute {
    MissingAttribute { element, attribute }
}

pub fn elements<'a, 'input>(node: Node<'a, 'input>) -> impl Iterator<Item = Node<'a, 'input>> {
    node.children().filter(Node::is_element)
}

pub fn named<'a, 'input>(
    node: Node<'a, 'input>,
    tag: &'static str,
) -> impl Iterator<Item = Node<'a, 'input>> {
    node.children().filter(move |child| child.has_tag_name(tag))
}

pub fn text<'a>(node: Node<'a, '_>) -> &'a str {
    node.text().unwrap_or_default()
}
