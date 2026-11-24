// SPDX-License-Identifier: GPL-3.0-only
use lavashell_build_script::constant_identifier;
use lavashell_keyboard_layout::{Key, Layout, Letters, Output, Page, Percent, Rows, Slot, Typed};
use proc_macro2::{Literal, TokenStream};
use quote::quote;
use thiserror::Error;

#[derive(Debug, Error)]
#[error("the layout id {0} is not a single Rust identifier once written as a constant name")]
pub struct CodeError(String);

pub fn quote_shipped_layouts(layouts: &[Layout]) -> Result<TokenStream, CodeError> {
    let names = (layouts.iter())
        .map(|layout| constant_identifier(layout.id).ok_or_else(|| CodeError(layout.id.to_owned())))
        .collect::<Result<Vec<_>, _>>()?;
    let layouts = layouts.iter().map(quote_layout);
    Ok(quote! {
        impl ShippedLayouts {
            pub const ALL: &[&::lavashell_keyboard_layout::Layout] = &[#(Self::#names),*];
            #(pub const #names: &::lavashell_keyboard_layout::Layout = &#layouts;)*
        }
    })
}

fn quote_layout(layout: &Layout) -> TokenStream {
    let (id, name) = (layout.id, layout.name);
    let arrangement = layout.arrangement;
    let language = layout.language.as_str();
    let region = quote_option(layout.region.map(|region| {
        let region = region.as_str();
        quote! { ::icu_locale_core::subtags::region!(#region) }
    }));
    let letters = quote_letters(&layout.letters);
    let (symbols, more_symbols) = (quote_rows(layout.symbols), quote_rows(layout.more_symbols));
    quote! {
        ::lavashell_keyboard_layout::Layout {
            id: #id,
            language: ::icu_locale_core::subtags::language!(#language),
            region: #region,
            name: #name,
            arrangement: #arrangement,
            letters: #letters,
            symbols: #symbols,
            more_symbols: #more_symbols,
        }
    }
}

fn quote_letters(letters: &Letters) -> TokenStream {
    let (off, automatic) = (quote_rows(letters.off), quote_rows(letters.automatic));
    let (manual, locked) = (quote_rows(letters.manual), quote_rows(letters.locked));
    quote! {
        ::lavashell_keyboard_layout::Letters {
            off: #off,
            automatic: #automatic,
            manual: #manual,
            locked: #locked,
        }
    }
}

fn quote_rows(rows: Rows) -> TokenStream {
    let rows = rows.iter().map(|row| {
        let slots = row.iter().map(quote_slot);
        quote! { &[#(#slots),*] }
    });
    quote! { &[#(#rows),*] }
}

fn quote_slot(slot: &Slot) -> TokenStream {
    let key = quote_option(slot.key.map(quote_key));
    let span = quote_percent(slot.span);
    quote! { ::lavashell_keyboard_layout::Slot { key: #key, span: #span } }
}

fn quote_percent(percent: Percent) -> TokenStream {
    let ten_thousandths = Literal::i32_unsuffixed(percent.ten_thousandths());
    quote! { ::lavashell_keyboard_layout::Percent::from_ten_thousandths(#ten_thousandths) }
}

fn quote_page(page: Page) -> TokenStream {
    let variant = match page {
        Page::Letters => quote! { Letters },
        Page::Symbols => quote! { Symbols },
        Page::MoreSymbols => quote! { MoreSymbols },
    };
    quote! { ::lavashell_keyboard_layout::Page::#variant }
}

fn quote_key(key: Key) -> TokenStream {
    let variant = match key {
        Key::Typed(typed) => {
            let typed = quote_typed(&typed);
            quote! { Typed(#typed) }
        }
        Key::Shift => quote! { Shift },
        Key::Delete => quote! { Delete },
        Key::Page(page) => {
            let page = quote_page(page);
            quote! { Page(#page) }
        }
        Key::Globe => quote! { Globe },
        Key::Hide => quote! { Hide },
        Key::Space => quote! { Space },
        Key::Action => quote! { Action },
    };
    quote! { ::lavashell_keyboard_layout::Key::#variant }
}

fn quote_typed(typed: &Typed) -> TokenStream {
    let output = quote_output(typed.output);
    let hint = quote_option(typed.hint.map(|hint| quote! { #hint }));
    let more = typed.more.iter().copied().map(quote_output);
    let variants = typed.variants.iter().copied().map(quote_output);
    quote! {
        ::lavashell_keyboard_layout::Typed {
            output: #output,
            hint: #hint,
            more: &[#(#more),*],
            variants: &[#(#variants),*],
        }
    }
}

fn quote_output(output: Output) -> TokenStream {
    let (label, text) = (output.label, output.text);
    quote! { ::lavashell_keyboard_layout::Output { label: #label, text: #text } }
}

fn quote_option(value: Option<TokenStream>) -> TokenStream {
    value.map_or_else(|| quote! { None }, |value| quote! { Some(#value) })
}
