// SPDX-License-Identifier: GPL-3.0-only
// https://doc.rust-lang.org/std/macro.include.html
use super::TestHook;
use crate::attributes::{CodeKind, code_kind};
use crate::error::Error;
use crate::findings::Finding;
use crate::modules::{Source, Sources, without_parent_components};
use proc_macro2::{Delimiter, TokenStream, TokenTree};
use std::collections::BTreeSet;
use std::path::{Path, PathBuf};
use syn::punctuated::Punctuated;
use syn::spanned::Spanned;
use syn::visit::{self, Visit};
use syn::{Expr, ExprLit, ExprMacro, ItemMod, Lit, LitStr, Macro, Token};

const INCLUDE: &str = "include";
const CONCATENATE: &str = "concat";
const ENVIRONMENT: &str = "env";
const PACKAGE_DIRECTORY_VARIABLE: &str = "CARGO_MANIFEST_DIR";
const BUILD_OUTPUT_VARIABLE: &str = "OUT_DIR";

enum Included {
    File(PathBuf),
    BuildOutput,
    Unresolved,
}

pub(super) struct IncludedSources<'sources> {
    pub sources: Vec<&'sources Source>,
    pub findings: Vec<Finding>,
}

pub(super) fn with_included<'sources>(
    crate_sources: impl Iterator<Item = &'sources Source>,
    package_directory: &Path,
    sources: &'sources Sources,
) -> Result<IncludedSources<'sources>, Error> {
    let mut pending: Vec<&Source> = crate_sources.collect();
    let mut seen: BTreeSet<&Path> = (pending.iter())
        .map(|source| source.path.as_path())
        .collect();
    let mut scanned = IncludedSources {
        sources: Vec::new(),
        findings: Vec::new(),
    };
    while let Some(source) = pending.pop() {
        scanned.sources.push(source);
        let mut includes = Includes {
            source_directory: source
                .path
                .parent()
                .ok_or_else(|| Error::NoParentDirectory {
                    path: source.path.clone(),
                })?,
            package_directory,
            found: Vec::new(),
        };
        includes.visit_file(&source.syntax);
        for (line, target) in includes.found {
            match target {
                Included::File(path) => {
                    let (path, file) =
                        sources
                            .get_key_value(&path)
                            .ok_or_else(|| Error::IncludedFile {
                                included_in: source.path.clone(),
                                path: path.clone(),
                            })?;
                    if seen.insert(path) {
                        pending.push(file);
                    }
                }
                Included::BuildOutput => {}
                Included::Unresolved => scanned.findings.push(Finding {
                    path: source.path.clone(),
                    line: Some(line),
                    rule: TestHook::UnresolvedInclude.into(),
                }),
            }
        }
    }
    Ok(scanned)
}

struct Includes<'paths> {
    source_directory: &'paths Path,
    package_directory: &'paths Path,
    found: Vec<(usize, Included)>,
}

fn names(invocation: &Macro, name: &str) -> bool {
    (invocation.path.segments.last()).is_some_and(|segment| segment.ident == name)
}

fn string(expression: &Expr) -> Option<&LitStr> {
    match expression {
        Expr::Lit(ExprLit {
            lit: Lit::Str(text),
            ..
        }) => Some(text),
        _ => None,
    }
}

impl Includes<'_> {
    fn resolve(&self, argument: TokenStream) -> Included {
        match syn::parse2::<Expr>(argument) {
            Ok(Expr::Lit(ExprLit {
                lit: Lit::Str(path),
                ..
            })) => Included::File(without_parent_components(
                &self.source_directory.join(path.value()),
            )),
            Ok(Expr::Macro(ExprMacro { mac, .. })) if names(&mac, CONCATENATE) => self
                .resolve_concatenation(&mac)
                .unwrap_or(Included::Unresolved),
            _ => Included::Unresolved,
        }
    }

    fn resolve_concatenation(&self, concatenation: &Macro) -> Option<Included> {
        let parts = concatenation
            .parse_body_with(Punctuated::<Expr, Token![,]>::parse_terminated)
            .ok()?;
        let mut parts = parts.iter();
        let Expr::Macro(ExprMacro {
            mac: environment, ..
        }) = parts.next()?
        else {
            return None;
        };
        if !names(environment, ENVIRONMENT) {
            return None;
        }
        let variable: LitStr = environment.parse_body().ok()?;
        let suffix: String = parts
            .map(|part| string(part).map(LitStr::value))
            .collect::<Option<String>>()?;
        match variable.value().as_str() {
            PACKAGE_DIRECTORY_VARIABLE => Some(Included::File(without_parent_components(
                &self.package_directory.join(suffix.trim_start_matches('/')),
            ))),
            BUILD_OUTPUT_VARIABLE => Some(Included::BuildOutput),
            _ => None,
        }
    }

    fn scan(&mut self, tokens: TokenStream) {
        let tokens: Vec<TokenTree> = tokens.into_iter().collect();
        for (index, token) in tokens.iter().enumerate() {
            match (token, &tokens[index + 1..]) {
                (
                    TokenTree::Ident(name),
                    [TokenTree::Punct(bang), TokenTree::Group(argument), ..],
                ) if name == INCLUDE
                    && bang.as_char() == '!'
                    && argument.delimiter() != Delimiter::None =>
                {
                    let included = self.resolve(argument.stream());
                    self.found.push((name.span().start().line, included));
                }
                (TokenTree::Group(group), _) => self.scan(group.stream()),
                _ => {}
            }
        }
    }
}

impl<'ast> Visit<'ast> for Includes<'_> {
    fn visit_item_mod(&mut self, module: &'ast ItemMod) {
        if !matches!(code_kind(&module.attrs), Ok(CodeKind::Test)) {
            visit::visit_item_mod(self, module);
        }
    }

    fn visit_macro(&mut self, invocation: &'ast Macro) {
        if names(invocation, INCLUDE) {
            let included = self.resolve(invocation.tokens.clone());
            self.found
                .push((invocation.path.span().start().line, included));
        } else {
            self.scan(invocation.tokens.clone());
        }
        visit::visit_macro(self, invocation);
    }
}
