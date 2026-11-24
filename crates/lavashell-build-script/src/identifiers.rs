// SPDX-License-Identifier: GPL-3.0-only
use proc_macro2::{Ident, TokenStream, TokenTree};

#[must_use]
pub fn constant_identifier(kebab_name: &str) -> Option<Ident> {
    let name = kebab_name.replace('-', "_").to_uppercase();
    let mut tokens = name.parse::<TokenStream>().ok()?.into_iter();
    match (tokens.next(), tokens.next()) {
        (Some(TokenTree::Ident(ident)), None) => Some(ident),
        _ => None,
    }
}

#[cfg(test)]
mod tests;
