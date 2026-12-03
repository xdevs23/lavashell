// SPDX-License-Identifier: GPL-3.0-only
// https://doc.rust-lang.org/reference/macros-by-example.html#hygiene
use super::{UsedDefinitions, item_key, item_keys};
use lavashell_reachability_facts::MacroFacts;
use rustc_ast::token::{Token, TokenKind};
use rustc_ast::tokenstream::{TokenStream, TokenTree};
use rustc_hir::ItemKind;
use rustc_hir::def::{CtorOf, DefKind, Res};
use rustc_middle::ty::TyCtxt;
use rustc_span::def_id::{CRATE_DEF_ID, DefId};
use rustc_span::{Symbol, kw};
use std::collections::HashSet;

struct CratePath {
    segments: Vec<Symbol>,
    names_macro: bool,
}

pub(super) fn macro_facts(tcx: TyCtxt<'_>) -> Vec<MacroFacts> {
    (tcx.hir_crate_items(()).definitions())
        .filter(|definition| matches!(tcx.def_kind(*definition), DefKind::Macro(_)))
        .filter_map(|definition| {
            let ItemKind::Macro(_named_by_its_item_key, macro_definition, _every_kind_is_scanned) =
                tcx.hir_expect_item(definition).kind
            else {
                return None;
            };
            let mut paths = Vec::new();
            crate_paths(&macro_definition.body.tokens, &mut paths);
            let mut used = UsedDefinitions::default();
            let mut macros = HashSet::new();
            for path in &paths {
                for resolved in resolve(tcx, path) {
                    use_resolved(tcx, resolved, &mut used, &mut macros);
                }
            }
            Some(MacroFacts {
                key: item_key(tcx, definition.to_def_id()),
                uses: used.keys(tcx),
                macros: item_keys(tcx, &macros),
            })
        })
        .collect()
}

fn identifier(tree: Option<&&TokenTree>) -> Option<Symbol> {
    match tree {
        Some(TokenTree::Token(
            Token {
                kind: TokenKind::Ident(name, _),
                ..
            },
            _,
        )) => Some(*name),
        _ => None,
    }
}

fn is_token(tree: Option<&&TokenTree>, wanted: &TokenKind) -> bool {
    matches!(tree, Some(TokenTree::Token(Token { kind, .. }, _)) if kind == wanted)
}

fn crate_paths(tokens: &TokenStream, paths: &mut Vec<CratePath>) {
    let trees: Vec<&TokenTree> = tokens.iter().collect();
    for (index, tree) in trees.iter().enumerate() {
        match tree {
            TokenTree::Delimited(.., nested) => crate_paths(nested, paths),
            TokenTree::Token(Token { kind, .. }, _)
                if *kind == TokenKind::Dollar
                    && identifier(trees.get(index + 1)) == Some(kw::Crate) =>
            {
                let mut segments = Vec::new();
                let mut next = index + 2;
                while is_token(trees.get(next), &TokenKind::PathSep)
                    && let Some(segment) = identifier(trees.get(next + 1))
                {
                    segments.push(segment);
                    next += 2;
                }
                let names_macro = is_token(trees.get(next), &TokenKind::Bang);
                paths.push(CratePath {
                    segments,
                    names_macro,
                });
            }
            TokenTree::Token(..) => {}
        }
    }
}

fn members(tcx: TyCtxt<'_>, scope: DefId, name: Symbol) -> Vec<DefId> {
    match tcx.def_kind(scope) {
        DefKind::Mod => {
            let children = match scope.as_local() {
                Some(local) => tcx.module_children_local(local),
                None => tcx.module_children(scope),
            };
            (children.iter())
                .filter(|child| child.ident.name == name)
                .filter_map(|child| match child.res {
                    Res::Def(_, definition) => Some(definition),
                    _ => None,
                })
                .collect()
        }
        DefKind::Struct | DefKind::Enum | DefKind::Union => {
            let variants = (tcx.adt_def(scope).variants().iter())
                .filter(|variant| variant.name == name)
                .map(|variant| variant.def_id);
            let associated = (tcx.inherent_impls(scope).iter()).flat_map(|implementation| {
                (tcx.associated_items(*implementation))
                    .filter_by_name_unhygienic(name)
                    .map(|item| item.def_id)
            });
            variants.chain(associated).collect()
        }
        DefKind::TyAlias => match tcx
            .type_of(scope)
            .instantiate_identity()
            .skip_normalization()
            .ty_adt_def()
        {
            Some(adt) => members(tcx, adt.did(), name),
            None => Vec::new(),
        },
        DefKind::Trait => (tcx.associated_items(scope))
            .filter_by_name_unhygienic(name)
            .map(|item| item.def_id)
            .collect(),
        _ => Vec::new(),
    }
}

fn resolve(tcx: TyCtxt<'_>, path: &CratePath) -> Vec<DefId> {
    let mut scopes = vec![CRATE_DEF_ID.to_def_id()];
    for (index, segment) in path.segments.iter().enumerate() {
        let last = index + 1 == path.segments.len();
        scopes = (scopes.iter())
            .flat_map(|scope| members(tcx, *scope, *segment))
            .filter(|member| {
                let names_macro = matches!(tcx.def_kind(*member), DefKind::Macro(_));
                !last || names_macro == path.names_macro
            })
            .collect();
    }
    scopes
}

fn use_resolved(
    tcx: TyCtxt<'_>,
    resolved: DefId,
    used: &mut UsedDefinitions,
    macros: &mut HashSet<DefId>,
) {
    let (set, definition) = match tcx.def_kind(resolved) {
        DefKind::AssocFn | DefKind::AssocConst { .. } if tcx.trait_of_assoc(resolved).is_some() => {
            (&mut used.trait_items, resolved)
        }
        DefKind::Fn
        | DefKind::Const { .. }
        | DefKind::Static { .. }
        | DefKind::AssocFn
        | DefKind::AssocConst { .. } => (&mut used.items, resolved),
        DefKind::Variant => {
            let _added = used.types.insert(tcx.parent(resolved));
            (&mut used.variants, resolved)
        }
        DefKind::Ctor(CtorOf::Variant, _) => {
            let variant = tcx.parent(resolved);
            let _added = used.types.insert(tcx.parent(variant));
            (&mut used.variants, variant)
        }
        DefKind::Ctor(CtorOf::Struct, _) => (&mut used.types, tcx.parent(resolved)),
        DefKind::Struct | DefKind::Enum | DefKind::Union => (&mut used.types, resolved),
        DefKind::Macro(_) => (macros, resolved),
        _ => return,
    };
    let _added = set.insert(definition);
}
