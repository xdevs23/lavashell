// SPDX-License-Identifier: GPL-3.0-only
use crate::grammar::source_of;
use std::collections::BTreeSet;
use tree_sitter::Node;

const SCOPE_ITEMS: [&str; 4] = ["function_item", "mod_item", "impl_item", "trait_item"];

#[derive(Clone, Copy, PartialEq, Eq)]
enum CommentKind {
    Plain,
    OuterDoc,
    InnerDoc,
}

impl CommentKind {
    fn of(comment: &Node<'_>) -> Self {
        if comment.child_by_field_name("outer").is_some() {
            Self::OuterDoc
        } else if comment.child_by_field_name("inner").is_some() {
            Self::InnerDoc
        } else {
            Self::Plain
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum SafetyBlock {
    Comment,
    Section,
}

pub fn safety_comments(comments: &[Node<'_>], text: &str) -> BTreeSet<usize> {
    safety_blocks(comments, text)
        .flat_map(|(_, block)| block)
        .map(Node::id)
        .collect()
}

pub fn safety_sections<'comments, 'tree>(
    comments: &'comments [Node<'tree>],
    text: &'comments str,
) -> impl Iterator<Item = &'comments [Node<'tree>]> {
    safety_blocks(comments, text)
        .filter(|(kind, _)| *kind == SafetyBlock::Section)
        .map(|(_, block)| block)
}

fn safety_blocks<'comments, 'tree>(
    comments: &'comments [Node<'tree>],
    text: &'comments str,
) -> impl Iterator<Item = (SafetyBlock, &'comments [Node<'tree>])> {
    let body = move |comment: &Node<'_>| source_of(comment, text);
    comments
        .chunk_by(move |above, below| {
            below.start_position().row == above.start_position().row + 1
                && body(above).starts_with("//")
                && body(below).starts_with("//")
                && CommentKind::of(above) == CommentKind::of(below)
        })
        .filter_map(move |block| {
            let (first, last) = (block.first()?, block.last()?);
            let below = last
                .next_sibling()
                .filter(|node| node.start_position().row == last.start_position().row + 1);
            let kind = if body(first).starts_with("// SAFETY:") {
                below
                    .is_some_and(holds_unsafe_code)
                    .then_some(SafetyBlock::Comment)
            } else {
                (body(first) == "/// # Safety" && below.is_some_and(declares_unsafe_contract))
                    .then_some(SafetyBlock::Section)
            };
            kind.map(|kind| (kind, block))
        })
}

fn children(node: Node<'_>) -> impl Iterator<Item = Node<'_>> {
    (0..node.child_count()).filter_map(move |index| node.child(index))
}

fn is_marked_unsafe(node: Node<'_>) -> bool {
    children(node).any(|child| {
        child.kind() == "unsafe"
            || child.kind() == "function_modifiers"
                && children(child).any(|modifier| modifier.kind() == "unsafe")
    })
}

fn holds_unsafe_code(node: Node<'_>) -> bool {
    node.kind() == "unsafe_block"
        || node.kind() == "impl_item" && is_marked_unsafe(node)
        || !SCOPE_ITEMS.contains(&node.kind()) && children(node).any(holds_unsafe_code)
}

fn declares_unsafe_contract(node: Node<'_>) -> bool {
    let mut item = node;
    while item.kind() == "attribute_item" {
        let Some(next) = item.next_sibling() else {
            return false;
        };
        item = next;
    }
    matches!(
        item.kind(),
        "function_item" | "function_signature_item" | "trait_item"
    ) && is_marked_unsafe(item)
}
