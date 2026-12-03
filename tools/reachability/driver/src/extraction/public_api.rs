// SPDX-License-Identifier: GPL-3.0-only
// https://doc.rust-lang.org/reference/visibility-and-privacy.html
use super::item_keys;
use lavashell_reachability_facts::PublicApi;
use rustc_hir::def::{DefKind, Res};
use rustc_middle::ty::{self, AssocKind, GenericArgsRef, Ty, TyCtxt};
use rustc_span::def_id::{CRATE_DEF_ID, DefId, LOCAL_CRATE};
use std::collections::{HashMap, HashSet};

pub(super) fn public_api(tcx: TyCtxt<'_>) -> PublicApi {
    let mut walk = PublicApiWalk {
        tcx,
        trait_impls: trait_impls_by_self_type(tcx),
        modules: HashSet::new(),
        opaque_types: HashSet::new(),
        items: HashSet::new(),
        nameable_types: HashSet::new(),
        obtainable_types: HashSet::new(),
        traits: HashSet::new(),
        macros: HashSet::new(),
    };
    walk.module(CRATE_DEF_ID.to_def_id());
    PublicApi {
        items: item_keys(tcx, &walk.items),
        nameable_types: item_keys(tcx, &walk.nameable_types),
        obtainable_types: item_keys(tcx, &walk.obtainable_types),
        traits: item_keys(tcx, &walk.traits),
        macros: item_keys(tcx, &walk.macros),
    }
}

fn trait_impls_by_self_type(tcx: TyCtxt<'_>) -> HashMap<DefId, Vec<DefId>> {
    let local = (tcx.all_local_trait_impls(()).values())
        .flatten()
        .map(|implementation| implementation.to_def_id());
    let foreign = (tcx.crates(()).iter())
        .filter(|crate_number| **crate_number != LOCAL_CRATE)
        .flat_map(|crate_number| tcx.trait_impls_in_crate(*crate_number).iter().copied());
    let mut implementations: HashMap<DefId, Vec<DefId>> = HashMap::new();
    for implementation in local.chain(foreign) {
        if let ty::Adt(adt, _) = tcx
            .type_of(implementation)
            .instantiate_identity()
            .skip_normalization()
            .kind()
        {
            implementations
                .entry(adt.did())
                .or_default()
                .push(implementation);
        }
    }
    implementations
}

struct PublicApiWalk<'tcx> {
    tcx: TyCtxt<'tcx>,
    trait_impls: HashMap<DefId, Vec<DefId>>,
    modules: HashSet<DefId>,
    opaque_types: HashSet<DefId>,
    items: HashSet<DefId>,
    nameable_types: HashSet<DefId>,
    obtainable_types: HashSet<DefId>,
    traits: HashSet<DefId>,
    macros: HashSet<DefId>,
}

impl<'tcx> PublicApiWalk<'tcx> {
    fn module(&mut self, module: DefId) {
        if !self.modules.insert(module) {
            return;
        }
        let children = match module.as_local() {
            Some(local) => self.tcx.module_children_local(local),
            None => self.tcx.module_children(module),
        };
        let exported: Vec<(DefKind, DefId)> = (children.iter())
            .filter(|child| child.vis.is_public())
            .filter_map(|child| match child.res {
                Res::Def(kind, definition) => Some((kind, definition)),
                _ => None,
            })
            .collect();
        for (kind, definition) in exported {
            match kind {
                DefKind::Mod => self.module(definition),
                DefKind::Struct | DefKind::Enum | DefKind::Union => self.nameable(definition),
                DefKind::TyAlias => self.alias(definition),
                DefKind::Trait | DefKind::TraitAlias => self.exported_trait(definition),
                DefKind::Fn => self.function(definition),
                DefKind::Const { .. } | DefKind::Static { .. } => {
                    let _added = self.items.insert(definition);
                    self.ty(self
                        .tcx
                        .type_of(definition)
                        .instantiate_identity()
                        .skip_normalization());
                }
                DefKind::Macro(_) => {
                    let _added = self.macros.insert(definition);
                }
                _ => {}
            }
        }
    }

    fn alias(&mut self, alias: DefId) {
        let target = self
            .tcx
            .type_of(alias)
            .instantiate_identity()
            .skip_normalization();
        if let ty::Adt(adt, _) = target.kind() {
            self.nameable(adt.did());
        }
        self.ty(target);
    }

    fn nameable(&mut self, adt: DefId) {
        let _added = self.nameable_types.insert(adt);
        self.obtainable(adt);
    }

    fn obtainable(&mut self, adt: DefId) {
        if !self.obtainable_types.insert(adt) {
            return;
        }
        let tcx = self.tcx;
        let definition = tcx.adt_def(adt);
        for field in definition.all_fields() {
            if field.vis.is_public() {
                self.ty(tcx
                    .type_of(field.did)
                    .instantiate_identity()
                    .skip_normalization());
            }
        }
        for implementation in tcx.inherent_impls(adt) {
            for item in tcx.associated_items(*implementation).in_definition_order() {
                if tcx.visibility(item.def_id).is_public() {
                    self.associated_item(item.def_id, item.kind);
                }
            }
        }
        let implementations = self.trait_impls.get(&adt).cloned().unwrap_or_default();
        for implementation in implementations {
            for item in tcx.associated_items(implementation).in_definition_order() {
                match item.kind {
                    AssocKind::Fn { .. } => self.signature(item.def_id),
                    AssocKind::Type { .. } | AssocKind::Const { .. } => {
                        self.ty(tcx
                            .type_of(item.def_id)
                            .instantiate_identity()
                            .skip_normalization());
                    }
                }
            }
        }
    }

    fn associated_item(&mut self, item: DefId, kind: AssocKind) {
        match kind {
            AssocKind::Fn { .. } => self.function(item),
            AssocKind::Const { .. } => {
                let _added = self.items.insert(item);
                self.ty(self
                    .tcx
                    .type_of(item)
                    .instantiate_identity()
                    .skip_normalization());
            }
            AssocKind::Type { .. } => self.ty(self
                .tcx
                .type_of(item)
                .instantiate_identity()
                .skip_normalization()),
        }
    }

    fn exported_trait(&mut self, exported: DefId) {
        if !self.traits.insert(exported) {
            return;
        }
        let tcx = self.tcx;
        for item in tcx.associated_items(exported).in_definition_order() {
            if let AssocKind::Fn { .. } = item.kind {
                if item.defaultness(tcx).has_value() {
                    let _added = self.items.insert(item.def_id);
                }
                self.signature(item.def_id);
            }
        }
        let supertraits: Vec<DefId> = (tcx.explicit_super_clauses_of(exported))
            .iter_identity_copied()
            .filter_map(|clause| Some(clause.skip_normalization().0.as_trait_clause()?.def_id()))
            .collect();
        for supertrait in supertraits {
            self.exported_trait(supertrait);
        }
    }

    fn function(&mut self, function: DefId) {
        let _added = self.items.insert(function);
        self.signature(function);
    }

    fn signature(&mut self, function: DefId) {
        let tcx = self.tcx;
        let signature = tcx
            .fn_sig(function)
            .instantiate_identity()
            .skip_normalization()
            .skip_binder();
        for ty in signature.inputs_and_output {
            self.ty(ty);
        }
        let clauses = tcx.clauses_of(function).instantiate_identity(tcx);
        for clause in clauses.clauses {
            self.clause(clause.skip_normalization());
        }
    }

    fn clause(&mut self, clause: ty::Clause<'tcx>) {
        match clause.kind().skip_binder() {
            ty::ClauseKind::Trait(predicate) => self.arguments(predicate.trait_ref.args),
            ty::ClauseKind::Projection(predicate) => {
                self.arguments(predicate.projection_term.args);
                if let Some(ty) = predicate.term.as_type() {
                    self.ty(ty);
                }
            }
            _ => {}
        }
    }

    fn arguments(&mut self, arguments: GenericArgsRef<'tcx>) {
        for argument in arguments {
            if let Some(ty) = argument.as_type() {
                self.ty(ty);
            }
        }
    }

    fn ty(&mut self, ty: Ty<'tcx>) {
        let components: Vec<Ty<'tcx>> = ty
            .walk()
            .filter_map(rustc_middle::ty::GenericArg::as_type)
            .collect();
        for component in components {
            match component.kind() {
                ty::Adt(adt, _) => self.obtainable(adt.did()),
                ty::Alias(_, alias) => {
                    if let ty::AliasTyKind::Opaque { def_id } = alias.kind {
                        self.opaque(def_id);
                    }
                }
                ty::Dynamic(predicates, ..) => {
                    if let Some(principal) = predicates.principal_def_id() {
                        self.exported_trait(principal);
                    }
                }
                _ => {}
            }
        }
    }

    fn opaque(&mut self, opaque: DefId) {
        if !self.opaque_types.insert(opaque) {
            return;
        }
        let tcx = self.tcx;
        self.ty(tcx
            .type_of(opaque)
            .instantiate_identity()
            .skip_normalization());
        let bounds: Vec<ty::Clause<'tcx>> = (tcx.explicit_item_bounds(opaque))
            .iter_identity_copied()
            .map(|bound| bound.skip_normalization().0)
            .collect();
        for bound in bounds {
            if let Some(bound_trait) = bound.as_trait_clause() {
                self.exported_trait(bound_trait.def_id());
            }
            self.clause(bound);
        }
    }
}
