// SPDX-License-Identifier: GPL-3.0-only
use lavashell_reachability_facts::{
    CodeOrigin, Collection, ConstEvaluationUses, CrateFacts, ItemKey, SourceFile, SourceLocation,
    Uses, VtableEntry,
};
use rustc_middle::ty::TyCtxt;
use rustc_middle::ty::print::{
    with_no_trimmed_paths, with_no_visible_paths, with_resolve_crate_name,
};
use rustc_span::def_id::{CrateNum, DefId, LOCAL_CRATE};
use rustc_span::hygiene::{ExpnKind, MacroKind};
use rustc_span::{ExpnData, FileName, Span, sym};
use std::collections::{BTreeSet, HashSet};
use std::path::Path;

mod bodies;
mod items;
mod macros;
mod public_api;

pub struct CrateUnit<'run> {
    pub collection: &'run Collection,
    pub package: &'run str,
    pub build_output: Option<&'run Path>,
}

#[derive(Clone, Copy)]
struct Extraction<'run, 'tcx> {
    tcx: TyCtxt<'tcx>,
    unit: &'run CrateUnit<'run>,
}

pub fn crate_facts(tcx: TyCtxt<'_>, unit: &CrateUnit<'_>) -> CrateFacts {
    let extraction = Extraction { tcx, unit };
    let public_library = unit.collection.is_public_library(unit.package) && items::is_library(tcx);
    CrateFacts {
        package: unit.package.to_owned(),
        crate_name: tcx.crate_name(LOCAL_CRATE).to_string(),
        bodies: bodies::body_facts(extraction),
        trait_impls: items::trait_impls(tcx),
        traits: items::traits(tcx),
        types: items::type_facts(extraction),
        entry_points: items::entry_points(extraction, public_library),
        macros: macros::macro_facts(tcx),
        public_api: public_library.then(|| public_api::public_api(tcx)),
        features: enabled_features(tcx),
    }
}

fn enabled_features(tcx: TyCtxt<'_>) -> Vec<String> {
    let features: BTreeSet<String> = (tcx.sess.config.iter())
        .filter(|(name, _)| *name == sym::feature)
        .filter_map(|(_, value)| value.map(|feature| feature.to_string()))
        .collect();
    features.into_iter().collect()
}

impl Extraction<'_, '_> {
    fn is_workspace_crate(self, krate: CrateNum) -> bool {
        krate == LOCAL_CRATE
            || (self.unit.collection).is_workspace_crate(self.tcx.crate_name(krate).as_str())
    }

    fn source_file(self, path: &Path) -> SourceFile {
        if let Some(build_output) = self.unit.build_output
            && let Ok(generated) = path.strip_prefix(build_output)
        {
            return SourceFile::BuildOutput {
                package: self.unit.package.to_owned(),
                path: generated.to_owned(),
            };
        }
        let collection = self.unit.collection;
        let path = collection.workspace_root.join(path);
        match path.strip_prefix(&collection.source_root) {
            Ok(member) => SourceFile::Workspace(member.to_owned()),
            Err(_outside_the_source_root) => SourceFile::OutsideWorkspace(path),
        }
    }

    fn is_workspace_macro(self, expansion: &ExpnData) -> bool {
        (expansion.macro_def_id).is_some_and(|definition| self.is_workspace_crate(definition.krate))
    }

    fn is_derived_outside_workspace(self, implementation: DefId) -> bool {
        let expansion = self.tcx.def_span(implementation).ctxt().outer_expn_data();
        self.tcx.is_automatically_derived(implementation)
            && matches!(expansion.kind, ExpnKind::Macro(MacroKind::Derive, _))
            && !self.is_workspace_macro(&expansion)
    }

    fn code_origin(self, definition: DefId) -> CodeOrigin {
        let tcx = self.tcx;
        let span = tcx.def_span(definition);
        if (tcx.impl_of_assoc(definition))
            .is_some_and(|implementation| self.is_derived_outside_workspace(implementation))
        {
            CodeOrigin::Derived
        } else if span
            .macro_backtrace()
            .any(|expansion| self.is_workspace_macro(&expansion))
        {
            CodeOrigin::Written
        } else if span.in_external_macro(tcx.sess.source_map()) {
            CodeOrigin::ForeignMacro
        } else {
            CodeOrigin::Written
        }
    }

    fn source_location(self, span: Span) -> Option<SourceLocation> {
        let span = span.source_callsite();
        if span.is_dummy() {
            return None;
        }
        let position = self.tcx.sess.source_map().lookup_char_pos(span.lo());
        let FileName::Real(file) = &position.file.name else {
            return None;
        };
        Some(SourceLocation {
            file: self.source_file(file.local_path()?),
            line: position.line,
            column: position.col.0 + 1,
        })
    }
}

fn item_key(tcx: TyCtxt<'_>, def_id: DefId) -> ItemKey {
    let hash = tcx.def_path_hash(def_id);
    ItemKey(format!(
        "{:016x}{:016x}",
        hash.stable_crate_id().as_u64(),
        hash.local_hash().as_u64()
    ))
}

fn item_name(tcx: TyCtxt<'_>, def_id: DefId) -> String {
    with_resolve_crate_name!(with_no_visible_paths!(with_no_trimmed_paths!(
        tcx.def_path_str(def_id)
    )))
}

fn item_keys(tcx: TyCtxt<'_>, definitions: &HashSet<DefId>) -> Vec<ItemKey> {
    let keys: BTreeSet<ItemKey> = (definitions.iter())
        .map(|definition| item_key(tcx, *definition))
        .collect();
    keys.into_iter().collect()
}

#[derive(Clone, Copy, PartialEq, Eq, Hash)]
struct VtableSlot {
    trait_definition: DefId,
    trait_item: DefId,
    implementation: DefId,
}

#[derive(Default)]
struct UsedDefinitions {
    items: HashSet<DefId>,
    compile_time_items: HashSet<DefId>,
    trait_items: HashSet<DefId>,
    virtual_calls: HashSet<DefId>,
    vtable_slots: HashSet<VtableSlot>,
    types: HashSet<DefId>,
    variants: HashSet<DefId>,
    const_evaluation_items: HashSet<DefId>,
    const_evaluation_trait_items: HashSet<DefId>,
}

impl UsedDefinitions {
    fn keys(&self, tcx: TyCtxt<'_>) -> Uses {
        let vtable_entries: BTreeSet<VtableEntry> = (self.vtable_slots.iter())
            .map(|slot| VtableEntry {
                trait_key: item_key(tcx, slot.trait_definition),
                trait_item: item_key(tcx, slot.trait_item),
                implementation: item_key(tcx, slot.implementation),
            })
            .collect();
        Uses {
            items: item_keys(tcx, &self.items),
            compile_time_items: item_keys(tcx, &self.compile_time_items),
            trait_items: item_keys(tcx, &self.trait_items),
            virtual_calls: item_keys(tcx, &self.virtual_calls),
            vtable_entries: vtable_entries.into_iter().collect(),
            types: item_keys(tcx, &self.types),
            variants: item_keys(tcx, &self.variants),
            const_evaluation: ConstEvaluationUses {
                items: item_keys(tcx, &self.const_evaluation_items),
                trait_items: item_keys(tcx, &self.const_evaluation_trait_items),
            },
        }
    }
}
