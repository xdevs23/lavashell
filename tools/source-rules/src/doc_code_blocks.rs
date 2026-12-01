// SPDX-License-Identifier: GPL-3.0-only
use crate::safety_comments::safety_sections;
use pulldown_cmark::{Event, Options, Parser, Tag};
use std::collections::BTreeSet;
use tree_sitter::Node;

// https://github.com/rust-lang/rust/blob/master/src/librustdoc/html/markdown.rs
const RUSTDOC_OPTIONS: Options = Options::ENABLE_TABLES
    .union(Options::ENABLE_FOOTNOTES)
    .union(Options::ENABLE_STRIKETHROUGH)
    .union(Options::ENABLE_TASKLISTS)
    .union(Options::ENABLE_SMART_PUNCTUATION);

pub fn safety_section_code_block_rows(comments: &[Node<'_>], text: &str) -> BTreeSet<usize> {
    safety_sections(comments, text)
        .flat_map(|section| {
            code_block_lines(&section_markdown(section, text))
                .into_iter()
                .map(|line| section[line].start_position().row)
        })
        .collect()
}

fn doc_line<'text>(comment: &Node<'_>, text: &'text str) -> &'text str {
    (comment.child_by_field_name("doc"))
        .and_then(|doc| text[doc.byte_range()].lines().next())
        .unwrap_or_default()
}

// https://github.com/rust-lang/rust/blob/master/compiler/rustc_resolve/src/rustdoc.rs
fn section_markdown(section: &[Node<'_>], text: &str) -> String {
    let lines: Vec<&str> = section
        .iter()
        .map(|comment| doc_line(comment, text))
        .collect();
    let indent = (lines.iter())
        .filter(|line| !line.trim().is_empty())
        .map(|line| line.len() - line.trim_start_matches([' ', '\t']).len())
        .min()
        .unwrap_or_default();
    (lines.iter())
        .map(|line| line.get(indent..).unwrap_or_default())
        .collect::<Vec<_>>()
        .join("\n")
}

fn code_block_lines(markdown: &str) -> Vec<usize> {
    Parser::new_ext(markdown, RUSTDOC_OPTIONS)
        .into_offset_iter()
        .filter(|(event, _)| matches!(event, Event::Start(Tag::CodeBlock(_))))
        .flat_map(|(_, range)| {
            let first = markdown[..range.start].matches('\n').count();
            let last = first + markdown[range].trim_end_matches('\n').matches('\n').count();
            first..=last
        })
        .collect()
}
