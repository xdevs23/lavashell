// SPDX-License-Identifier: GPL-3.0-only
use super::{Extraction, item_key, item_name};
use lavashell_reachability_facts::{
    CodeOrigin, ImplItem, ItemKey, TraitImpl, TypeFacts, VariantFacts,
};
use rustc_hir::def::DefKind;
use rustc_middle::middle::codegen_fn_attrs::CodegenFnAttrFlags;
use rustc_middle::ty::{self, Ty, TyCtxt};
use rustc_session::config::CrateType;
use rustc_span::def_id::DefId;
use std::collections::BTreeSet;

pub(super) fn is_library(tcx: TyCtxt<'_>) -> bool {
    (tcx.crate_types().iter()).any(|crate_type| {
        matches!(
            crate_type,
            CrateType::Rlib | CrateType::Dylib | CrateType::Cdylib | CrateType::StaticLib
        )
    })
}

fn adts_in(ty: Ty<'_>) -> impl Iterator<Item = DefId> {
    ty.walk()
        .filter_map(|argument| match argument.as_type()?.kind() {
            ty::Adt(definition, _) => Some(definition.did()),
            _ => None,
        })
}

fn local_definitions(tcx: TyCtxt<'_>) -> impl Iterator<Item = DefId> {
    tcx.hir_crate_items(())
        .definitions()
        .map(rustc_span::def_id::LocalDefId::to_def_id)
}

fn header_definitions(tcx: TyCtxt<'_>, header: ty::TraitRef<'_>) -> Vec<ItemKey> {
    let definitions: BTreeSet<ItemKey> = (header.args.iter())
        .filter_map(rustc_middle::ty::GenericArg::as_type)
        .flat_map(rustc_middle::ty::Ty::walk)
        .filter_map(|component| match component.as_type()?.kind() {
            ty::Adt(adt, _) => Some(adt.did()),
            ty::Dynamic(predicates, _) => predicates.principal_def_id(),
            _ => None,
        })
        .map(|definition| item_key(tcx, definition))
        .collect();
    definitions.into_iter().collect()
}

pub(super) fn trait_impls(tcx: TyCtxt<'_>) -> Vec<TraitImpl> {
    let mut trait_impls = Vec::new();
    for (trait_definition, implementations) in tcx.all_local_trait_impls(()) {
        for implementation in implementations {
            let implementation = implementation.to_def_id();
            let header = tcx
                .impl_trait_ref(implementation)
                .instantiate_identity()
                .skip_normalization();
            let self_type = match header.self_ty().kind() {
                ty::Adt(definition, _) => Some(item_key(tcx, definition.did())),
                _ => None,
            };
            let items = (tcx.associated_item_def_ids(implementation).iter())
                .filter_map(|item| {
                    Some(ImplItem {
                        item: item_key(tcx, *item),
                        trait_item: item_key(tcx, tcx.associated_item(*item).trait_item_def_id()?),
                    })
                })
                .collect();
            trait_impls.push(TraitImpl {
                trait_key: item_key(tcx, *trait_definition),
                self_type,
                header_definitions: header_definitions(tcx, header),
                items,
            });
        }
    }
    trait_impls
}

pub(super) fn traits(tcx: TyCtxt<'_>) -> Vec<ItemKey> {
    local_definitions(tcx)
        .filter(|definition| {
            matches!(
                tcx.def_kind(*definition),
                DefKind::Trait | DefKind::TraitAlias
            )
        })
        .map(|definition| item_key(tcx, definition))
        .collect()
}

pub(super) fn type_facts(extraction: Extraction<'_, '_>) -> Vec<TypeFacts> {
    let tcx = extraction.tcx;
    local_definitions(tcx)
        .filter(|definition| {
            matches!(
                tcx.def_kind(*definition),
                DefKind::Struct | DefKind::Enum | DefKind::Union
            )
        })
        .map(|definition| {
            let adt = tcx.adt_def(definition);
            let field_types: BTreeSet<ItemKey> = (adt.all_fields())
                .flat_map(|field| {
                    adts_in(
                        tcx.type_of(field.did)
                            .instantiate_identity()
                            .skip_normalization(),
                    )
                })
                .map(|field_type| item_key(tcx, field_type))
                .collect();
            let variants = if adt.is_enum() {
                (adt.variants().iter())
                    .map(|variant| VariantFacts {
                        key: item_key(tcx, variant.def_id),
                        name: item_name(tcx, variant.def_id),
                        location: extraction.source_location(tcx.def_span(variant.def_id)),
                    })
                    .collect()
            } else {
                Vec::new()
            };
            TypeFacts {
                key: item_key(tcx, definition),
                origin: extraction.code_origin(definition),
                field_types: field_types.into_iter().collect(),
                destructor: (tcx.adt_destructor(definition))
                    .map(|destructor| item_key(tcx, destructor.did)),
                variants,
            }
        })
        .collect()
}

fn exports_symbol(tcx: TyCtxt<'_>, definition: DefId) -> bool {
    matches!(
        tcx.def_kind(definition),
        DefKind::Fn | DefKind::AssocFn | DefKind::Static { .. }
    ) && tcx.codegen_fn_attrs(definition).contains_extern_indicator()
}

fn foreign_macro_keeps_static(extraction: Extraction<'_, '_>, definition: DefId) -> bool {
    let tcx = extraction.tcx;
    if !matches!(tcx.def_kind(definition), DefKind::Static { .. }) {
        return false;
    }
    let attributes = tcx.codegen_fn_attrs(definition);
    let kept = attributes.link_section.is_some()
        || (attributes.flags)
            .intersects(CodegenFnAttrFlags::USED_COMPILER | CodegenFnAttrFlags::USED_LINKER);
    kept && extraction.code_origin(definition) == CodeOrigin::ForeignMacro
}

fn is_procedural_macro(tcx: TyCtxt<'_>, definition: DefId) -> bool {
    tcx.crate_types().contains(&CrateType::ProcMacro)
        && tcx.def_kind(definition) == DefKind::Fn
        && tcx.visibility(definition).is_public()
}

pub(super) fn entry_points(extraction: Extraction<'_, '_>, public_library: bool) -> Vec<ItemKey> {
    let tcx = extraction.tcx;
    let main = tcx.entry_fn(()).map(|(definition, _)| definition);
    let exported = local_definitions(tcx).filter(|definition| {
        (public_library && exports_symbol(tcx, *definition))
            || foreign_macro_keeps_static(extraction, *definition)
            || is_procedural_macro(tcx, *definition)
    });
    let keys: BTreeSet<ItemKey> = (main.into_iter().chain(exported))
        .map(|definition| item_key(tcx, definition))
        .collect();
    keys.into_iter().collect()
}
