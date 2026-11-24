// SPDX-License-Identifier: GPL-3.0-only
use std::path::PathBuf;

use proc_macro2::{Delimiter, Spacing, TokenStream, TokenTree};

use crate::{BuildScriptError, write};

pub fn write_code(file: PathBuf, code: TokenStream) -> Result<(), BuildScriptError> {
    let mut text = String::new();
    push_code(&mut text, code);
    write(file, text)
}

fn push_code(text: &mut String, code: TokenStream) {
    for token in code {
        match token {
            TokenTree::Group(group) => {
                let (open, close) = match group.delimiter() {
                    Delimiter::Parenthesis => ("(", ") "),
                    Delimiter::Brace => ("{", "} "),
                    Delimiter::Bracket => ("[", "] "),
                    Delimiter::None => ("", ""),
                };
                text.push_str(open);
                push_code(text, group.stream());
                text.push_str(close);
            }
            TokenTree::Punct(punct) => {
                text.push(punct.as_char());
                match (punct.as_char(), punct.spacing()) {
                    (',' | ';', _) => text.push('\n'),
                    (_, Spacing::Alone) => text.push(' '),
                    (_, Spacing::Joint) => {}
                }
            }
            TokenTree::Ident(ident) => {
                text.push_str(&ident.to_string());
                text.push(' ');
            }
            TokenTree::Literal(literal) => {
                push_literal(text, &literal.to_string());
                text.push(' ');
            }
        }
    }
}

fn push_literal(text: &mut String, literal: &str) {
    if !literal.bytes().all(|byte| byte.is_ascii_digit()) {
        text.push_str(literal);
        return;
    }
    for (index, digit) in literal.char_indices() {
        if index > 0 && (literal.len() - index).is_multiple_of(3) {
            text.push('_');
        }
        text.push(digit);
    }
}

#[cfg(test)]
mod tests;
