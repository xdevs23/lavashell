// SPDX-License-Identifier: GPL-3.0-only
// https://www.w3.org/TR/WGSL/#comments

const LINE_OPEN: &str = "//";
const BLOCK_OPEN: &str = "/*";
const BLOCK_CLOSE: &str = "*/";

pub struct ShaderComment<'text> {
    pub row: usize,
    pub text: &'text str,
}

pub fn shader_comments(text: &str) -> Vec<ShaderComment<'_>> {
    let mut comments = Vec::new();
    let mut at = 0;
    while let Some(rest) = text.get(at..).filter(|rest| !rest.is_empty()) {
        let end = if rest.starts_with(LINE_OPEN) {
            at + rest.find('\n').unwrap_or(rest.len())
        } else if rest.starts_with(BLOCK_OPEN) {
            at + block_length(rest)
        } else {
            at += rest.chars().next().map_or(1, char::len_utf8);
            continue;
        };
        comments.push(ShaderComment {
            row: text[..at].matches('\n').count(),
            text: &text[at..end],
        });
        at = end;
    }
    comments
}

fn block_length(block: &str) -> usize {
    let mut depth = 0_usize;
    let mut at = 0;
    while let Some(rest) = block.get(at..).filter(|rest| !rest.is_empty()) {
        if rest.starts_with(BLOCK_OPEN) {
            depth += 1;
            at += BLOCK_OPEN.len();
        } else if rest.starts_with(BLOCK_CLOSE) {
            depth -= 1;
            at += BLOCK_CLOSE.len();
            if depth == 0 {
                return at;
            }
        } else {
            at += rest.chars().next().map_or(1, char::len_utf8);
        }
    }
    block.len()
}
