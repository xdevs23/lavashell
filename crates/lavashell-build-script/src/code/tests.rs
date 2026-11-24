// SPDX-License-Identifier: GPL-3.0-only
use proc_macro2::LexError;
use quote::quote;

use super::*;

fn written(code: &TokenStream) -> String {
    let mut text = String::new();
    push_code(&mut text, code.clone());
    text
}

#[test]
fn written_code_ends_a_line_after_each_comma_and_semicolon_outside_strings() -> Result<(), LexError>
{
    let code = quote! { const LABELS: &[&'static str] = &["a, b", "c"]; };
    let text = written(&code);
    assert_eq!(text.lines().count(), 2, "{text}");
    assert_eq!(text.parse::<TokenStream>()?.to_string(), code.to_string());
    Ok(())
}

#[test]
fn written_code_groups_the_digits_of_each_integer_by_thousands() {
    let text = written(&quote! { spans(1000000, 90910, 500, 2.5); });
    assert!(
        text.contains("(1_000_000 ,\n90_910 ,\n500 ,\n2.5 ) ;"),
        "{text}"
    );
}
