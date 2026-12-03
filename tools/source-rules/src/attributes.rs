// SPDX-License-Identifier: GPL-3.0-only
use syn::ext::IdentExt;
use syn::punctuated::Punctuated;
use syn::{Attribute, Meta, MetaList, Path, Token};

const CONDITION_COUNT: usize = 1;

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum CodeKind {
    Production,
    Test,
}

pub fn configured_attributes(list: &MetaList) -> syn::Result<impl Iterator<Item = Meta>> {
    Ok(list
        .parse_args_with(Punctuated::<Meta, Token![,]>::parse_terminated)?
        .into_iter()
        .skip(CONDITION_COUNT))
}

pub fn names(path: &Path, name: &str) -> bool {
    path.get_ident()
        .is_some_and(|identifier| identifier.unraw() == name)
}

pub fn code_kind(attributes: &[Attribute]) -> syn::Result<CodeKind> {
    for attribute in attributes {
        if attribute_kind(&attribute.meta)? == CodeKind::Test {
            return Ok(CodeKind::Test);
        }
    }
    Ok(CodeKind::Production)
}

pub fn attribute_kind(attribute: &Meta) -> syn::Result<CodeKind> {
    match attribute {
        Meta::List(list) if names(&list.path, "cfg") => condition_kind(&list.parse_args()?),
        Meta::Path(_) | Meta::List(_) | Meta::NameValue(_) => Ok(CodeKind::Production),
    }
}

fn kind_of_required(
    conditions: impl IntoIterator<Item = syn::Result<Meta>>,
) -> syn::Result<CodeKind> {
    for condition in conditions {
        if condition_kind(&condition?)? == CodeKind::Test {
            return Ok(CodeKind::Test);
        }
    }
    Ok(CodeKind::Production)
}

fn condition_kind(condition: &Meta) -> syn::Result<CodeKind> {
    match condition {
        Meta::Path(path) if names(path, "test") => Ok(CodeKind::Test),
        Meta::List(list) if names(&list.path, "all") => kind_of_required(
            list.parse_args_with(Punctuated::<Meta, Token![,]>::parse_terminated)?
                .into_iter()
                .map(Ok),
        ),
        _ => Ok(CodeKind::Production),
    }
}
