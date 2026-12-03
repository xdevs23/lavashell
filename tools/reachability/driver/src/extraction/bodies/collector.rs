// SPDX-License-Identifier: GPL-3.0-only
// https://rustc-dev-guide.rust-lang.org/backend/monomorph.html#collection
use crate::extraction::{Extraction, UsedDefinitions, VtableSlot};
use rustc_hir::def::{CtorOf, DefKind};
use rustc_middle::mir::interpret::AllocId;
use rustc_middle::traits::{CodegenObligationError, ImplSource};
use rustc_middle::ty::elaborate::supertraits;
use rustc_middle::ty::{
    self, AdtDef, AssocKind, Binder, GenericArgsRef, Instance, InstanceKind,
    PolyExistentialTraitRef, ShimKind, TraitRef, Ty, TyCtxt, TypeVisitableExt, TypingEnv,
    Unnormalized,
};
use rustc_span::def_id::DefId;
use std::collections::HashSet;

mod constants;

#[derive(Clone, Copy)]
pub(super) enum Evaluation {
    Runtime,
    CompileTime,
}

enum Selection<'tcx> {
    Implementation {
        implementation: DefId,
        arguments: GenericArgsRef<'tcx>,
    },
    Generic,
    Unavailable,
}

impl<'tcx> Selection<'tcx> {
    fn without_written_implementation(trait_ref: TraitRef<'tcx>) -> Self {
        if trait_ref.has_non_region_param() {
            Self::Generic
        } else {
            Self::Unavailable
        }
    }
}

#[derive(Clone, Copy)]
enum ReachableThrough {
    Call,
    Vtable,
}

pub(super) struct UseCollector<'run, 'tcx> {
    pub extraction: Extraction<'run, 'tcx>,
    pub typing_env: TypingEnv<'tcx>,
    pub used: UsedDefinitions,
    pub constructed: Vec<DefId>,
    foreign_instances: HashSet<(DefId, GenericArgsRef<'tcx>)>,
    instantiated: HashSet<(DefId, GenericArgsRef<'tcx>)>,
    allocations: HashSet<AllocId>,
    decoded: HashSet<(AllocId, rustc_abi::Size, Ty<'tcx>)>,
}

impl<'run, 'tcx> UseCollector<'run, 'tcx> {
    pub fn new(extraction: Extraction<'run, 'tcx>, typing_env: TypingEnv<'tcx>) -> Self {
        Self {
            extraction,
            typing_env,
            used: UsedDefinitions::default(),
            constructed: Vec::new(),
            foreign_instances: HashSet::new(),
            instantiated: HashSet::new(),
            allocations: HashSet::new(),
            decoded: HashSet::new(),
        }
    }

    pub fn tcx(&self) -> TyCtxt<'tcx> {
        self.extraction.tcx
    }

    pub fn use_types_in(&mut self, ty: Ty<'tcx>) {
        for component in ty.walk().filter_map(rustc_middle::ty::GenericArg::as_type) {
            match component.kind() {
                ty::Adt(adt, _) => {
                    let _added = self.used.types.insert(adt.did());
                }
                ty::Closure(definition, _)
                | ty::Coroutine(definition, _)
                | ty::CoroutineClosure(definition, _) => {
                    let _added = self.used.items.insert(*definition);
                }
                _ => {}
            }
        }
    }

    pub fn construct(&mut self, adt: AdtDef<'tcx>, variant: DefId) {
        let _added = self.used.types.insert(adt.did());
        self.constructed.push(variant);
    }

    fn construct_every_variant(&mut self, ty: Ty<'tcx>) {
        let enums: Vec<AdtDef<'tcx>> = (ty.walk())
            .filter_map(|argument| match argument.as_type()?.kind() {
                ty::Adt(adt, _) if adt.is_enum() => Some(*adt),
                _ => None,
            })
            .collect();
        for adt in enums {
            for variant in adt.variants() {
                self.construct(adt, variant.def_id);
            }
        }
    }

    fn normalized(&self, ty: Ty<'tcx>) -> Ty<'tcx> {
        match (self.tcx()).try_normalize_erasing_regions(self.typing_env, Unnormalized::new(ty)) {
            Ok(normalized) => normalized,
            Err(_type_stays_generic_in_this_body) => ty,
        }
    }

    fn resolve(
        &self,
        definition: DefId,
        arguments: GenericArgsRef<'tcx>,
    ) -> Option<Instance<'tcx>> {
        match Instance::try_resolve(self.tcx(), self.typing_env, definition, arguments) {
            Ok(Some(instance)) => Some(instance),
            Ok(None) => None,
            Err(_already_reported_by_the_compiler) => None,
        }
    }

    fn is_workspace_definition(&self, definition: DefId) -> bool {
        self.extraction.is_workspace_crate(definition.krate)
    }

    pub fn use_instance(&mut self, instance: Instance<'tcx>) {
        match instance.def {
            InstanceKind::Item(definition)
            | InstanceKind::Shim(
                ShimKind::Reify(definition, _)
                | ShimKind::VTable(definition)
                | ShimKind::ClosureOnce {
                    closure: definition,
                    ..
                },
            ) => self.use_definition(definition, instance.args),
            InstanceKind::Shim(ShimKind::FnPtr(_, ty)) => {
                if let ty::FnDef(definition, arguments) = ty.kind() {
                    let arguments = self.tcx().instantiate_bound_regions_with_erased(*arguments);
                    self.use_function(*definition, arguments);
                }
            }
            InstanceKind::Virtual(definition, _) => {
                let _added = self.used.virtual_calls.insert(definition);
            }
            InstanceKind::Shim(_) | InstanceKind::Intrinsic(_) | InstanceKind::LlvmIntrinsic(_) => {
            }
        }
    }

    fn use_definition(&mut self, definition: DefId, arguments: GenericArgsRef<'tcx>) {
        let _added = self.used.items.insert(definition);
        if self.is_workspace_definition(definition) {
            self.use_instantiated_bounds(definition, arguments);
        } else {
            self.use_foreign_bounds(definition, arguments);
        }
    }

    fn use_instantiated_bounds(&mut self, definition: DefId, arguments: GenericArgsRef<'tcx>) {
        if arguments.is_empty()
            || arguments.has_escaping_bound_vars()
            || !self.instantiated.insert((definition, arguments))
        {
            return;
        }
        let tcx = self.tcx();
        let clauses = tcx
            .clauses_of(definition)
            .instantiate(tcx, arguments)
            .clauses;
        for clause in clauses {
            let Some(bound) = clause.skip_normalization().as_trait_clause() else {
                continue;
            };
            let bound = tcx.instantiate_bound_regions_with_erased(bound);
            if !self.mentions_workspace(bound.trait_ref.args) {
                continue;
            }
            for trait_ref in self.supertrait_refs(bound.trait_ref) {
                if let Selection::Implementation {
                    implementation,
                    arguments,
                } = self.select(trait_ref)
                    && !self.is_workspace_definition(implementation)
                {
                    self.use_foreign_bounds(implementation, arguments);
                }
            }
        }
    }

    pub fn use_function(&mut self, definition: DefId, arguments: GenericArgsRef<'tcx>) {
        for argument in arguments {
            if let Some(ty) = argument.as_type() {
                self.use_types_in(ty);
            }
        }
        match self.tcx().def_kind(definition) {
            DefKind::Ctor(CtorOf::Variant, _) => {
                let variant = self.tcx().parent(definition);
                let adt = self.tcx().adt_def(self.tcx().parent(variant));
                self.construct(adt, variant);
            }
            DefKind::Ctor(CtorOf::Struct, _) => {
                let _added = self.used.types.insert(self.tcx().parent(definition));
            }
            _ if self.tcx().trait_of_assoc(definition).is_some() => {
                if let Some(instance) = self.resolve(definition, arguments) {
                    self.use_instance(instance);
                } else {
                    let _added = self.used.trait_items.insert(definition);
                    self.use_own_bounds(definition, arguments);
                }
            }
            _ => self.use_definition(definition, arguments),
        }
    }

    pub fn use_constant(
        &mut self,
        definition: DefId,
        arguments: GenericArgsRef<'tcx>,
        evaluation: Evaluation,
    ) {
        let resolved = if self.tcx().trait_of_assoc(definition).is_some() {
            if let Some(instance) = self.resolve(definition, arguments) {
                instance.def_id()
            } else {
                let _added = self.used.trait_items.insert(definition);
                let _added = self.used.const_evaluation_trait_items.insert(definition);
                return;
            }
        } else {
            definition
        };
        match evaluation {
            Evaluation::Runtime => {
                let _added = self.used.items.insert(resolved);
                let _added = self.used.const_evaluation_items.insert(resolved);
            }
            Evaluation::CompileTime => {
                let _added = self.used.compile_time_items.insert(resolved);
            }
        }
    }

    pub fn use_call(&mut self, definition: DefId, arguments: GenericArgsRef<'tcx>) {
        if self.tcx().trait_of_assoc(definition).is_none() {
            let _added = self.used.const_evaluation_items.insert(definition);
        } else if let Some(instance) = self.resolve(definition, arguments) {
            let _added = self.used.const_evaluation_items.insert(instance.def_id());
        } else {
            let _added = self.used.const_evaluation_trait_items.insert(definition);
        }
    }

    fn mentions_workspace(&self, arguments: GenericArgsRef<'tcx>) -> bool {
        (arguments.iter())
            .filter_map(rustc_middle::ty::GenericArg::as_type)
            .flat_map(rustc_middle::ty::Ty::walk)
            .filter_map(rustc_middle::ty::GenericArg::as_type)
            .any(|component| match component.kind() {
                ty::Param(_) => true,
                ty::Adt(adt, _) => self.is_workspace_definition(adt.did()),
                ty::FnDef(definition, _)
                | ty::Closure(definition, _)
                | ty::Coroutine(definition, _)
                | ty::CoroutineClosure(definition, _) => self.is_workspace_definition(*definition),
                ty::Dynamic(predicates, _) => (predicates.principal_def_id())
                    .is_some_and(|principal| self.is_workspace_definition(principal)),
                ty::Alias(_, alias) => matches!(
                    alias.kind,
                    ty::AliasTyKind::Opaque { def_id } if self.is_workspace_definition(def_id)
                ),
                _ => false,
            })
    }

    fn use_foreign_bounds(&mut self, definition: DefId, arguments: GenericArgsRef<'tcx>) {
        if arguments.has_escaping_bound_vars()
            || !self.foreign_instances.insert((definition, arguments))
        {
            return;
        }
        let tcx = self.tcx();
        let clauses = tcx
            .clauses_of(definition)
            .instantiate(tcx, arguments)
            .clauses;
        for clause in clauses {
            if let Some(bound) = clause.skip_normalization().as_trait_clause() {
                let bound = tcx.instantiate_bound_regions_with_erased(bound);
                self.use_trait_implementation(bound.trait_ref);
            }
        }
    }

    fn use_own_bounds(&mut self, definition: DefId, arguments: GenericArgsRef<'tcx>) {
        if arguments.has_escaping_bound_vars() {
            return;
        }
        let tcx = self.tcx();
        let clauses: Vec<ty::Clause<'tcx>> =
            (tcx.clauses_of(definition).instantiate_own(tcx, arguments))
                .map(|(clause, _span)| clause.skip_normalization())
                .collect();
        for clause in clauses {
            if let Some(bound) = clause.as_trait_clause() {
                let bound = tcx.instantiate_bound_regions_with_erased(bound);
                self.use_trait_implementation(bound.trait_ref);
            }
        }
    }

    fn supertrait_refs(&self, trait_ref: TraitRef<'tcx>) -> Vec<TraitRef<'tcx>> {
        let tcx = self.tcx();
        supertraits(tcx, Binder::dummy(trait_ref))
            .map(|supertrait| tcx.instantiate_bound_regions_with_erased(supertrait))
            .collect()
    }

    fn callable_items(&self, trait_definition: DefId) -> Vec<DefId> {
        (self
            .tcx()
            .associated_items(trait_definition)
            .in_definition_order())
        .filter(|item| matches!(item.kind, AssocKind::Fn { .. } | AssocKind::Const { .. }))
        .map(|item| item.def_id)
        .collect()
    }

    fn select(&self, trait_ref: TraitRef<'tcx>) -> Selection<'tcx> {
        let tcx = self.tcx();
        let trait_ref = match tcx
            .try_normalize_erasing_regions(self.typing_env, Unnormalized::new(trait_ref))
        {
            Ok(normalized) => normalized,
            Err(_projection_without_a_type_in_this_body) => return Selection::Unavailable,
        };
        match tcx.codegen_select_candidate(self.typing_env.as_query_input(trait_ref)) {
            Ok(ImplSource::UserDefined(data)) => Selection::Implementation {
                implementation: data.impl_def_id,
                arguments: data.args,
            },
            Ok(ImplSource::Param(_)) => Selection::Generic,
            Ok(ImplSource::Builtin(..))
            | Err(CodegenObligationError::Ambiguity | CodegenObligationError::Unimplemented) => {
                Selection::without_written_implementation(trait_ref)
            }
            Err(CodegenObligationError::UnconstrainedParam(_already_reported_by_the_compiler)) => {
                Selection::without_written_implementation(trait_ref)
            }
        }
    }

    fn implementor(&self, implementation: DefId, trait_item: DefId) -> Option<DefId> {
        let tcx = self.tcx();
        (tcx.impl_item_implementor_ids(implementation)
            .get(&trait_item)
            .copied())
        .or_else(|| {
            (tcx.associated_item(trait_item).defaultness(tcx).has_value()).then_some(trait_item)
        })
    }

    fn use_implementation(&mut self, trait_ref: TraitRef<'tcx>, reachable: ReachableThrough) {
        for trait_ref in self.supertrait_refs(trait_ref) {
            let items = self.callable_items(trait_ref.def_id);
            match self.select(trait_ref) {
                Selection::Implementation {
                    implementation,
                    arguments,
                } => {
                    for trait_item in items {
                        let Some(implementor) = self.implementor(implementation, trait_item) else {
                            continue;
                        };
                        if !self.is_workspace_definition(implementor) {
                            continue;
                        }
                        let _added = match reachable {
                            ReachableThrough::Call => self.used.items.insert(implementor),
                            ReachableThrough::Vtable => self.used.vtable_slots.insert(VtableSlot {
                                trait_definition: trait_ref.def_id,
                                trait_item,
                                implementation: implementor,
                            }),
                        };
                    }
                    if self.is_workspace_definition(implementation) {
                        self.use_instantiated_bounds(implementation, arguments);
                    } else {
                        self.use_foreign_bounds(implementation, arguments);
                    }
                }
                Selection::Generic => self.used.trait_items.extend(items),
                Selection::Unavailable => {}
            }
        }
    }

    fn use_trait_implementation(&mut self, trait_ref: TraitRef<'tcx>) {
        if self.mentions_workspace(trait_ref.args) {
            self.use_implementation(trait_ref, ReachableThrough::Call);
        }
    }

    pub fn use_unsizing(&mut self, source: Ty<'tcx>, target: Ty<'tcx>) {
        let mut unsized_values = Vec::new();
        unsized_pairs(
            self.normalized(source),
            self.normalized(target),
            &mut unsized_values,
        );
        for (concrete, principal) in unsized_values {
            self.use_vtable(concrete, principal);
        }
    }

    pub fn use_vtable(
        &mut self,
        concrete: Ty<'tcx>,
        principal: Option<PolyExistentialTraitRef<'tcx>>,
    ) {
        self.use_types_in(concrete);
        if let Some(principal) = principal
            && !matches!(concrete.kind(), ty::Dynamic(..))
        {
            let tcx = self.tcx();
            let trait_ref =
                tcx.instantiate_bound_regions_with_erased(principal.with_self_ty(tcx, concrete));
            self.use_implementation(trait_ref, ReachableThrough::Vtable);
        }
    }
}

fn unsized_pairs<'tcx>(
    source: Ty<'tcx>,
    target: Ty<'tcx>,
    pairs: &mut Vec<(Ty<'tcx>, Option<PolyExistentialTraitRef<'tcx>>)>,
) {
    match (source.kind(), target.kind()) {
        (ty::Dynamic(..), _) => {}
        (_, ty::Dynamic(predicates, _)) => pairs.push((source, predicates.principal())),
        (
            ty::Ref(_, source, _) | ty::RawPtr(source, _),
            ty::Ref(_, target, _) | ty::RawPtr(target, _),
        ) => {
            unsized_pairs(*source, *target, pairs);
        }
        (ty::Adt(source_adt, source_arguments), ty::Adt(target_adt, target_arguments))
            if source_adt == target_adt =>
        {
            for (source, target) in source_arguments.types().zip(target_arguments.types()) {
                unsized_pairs(source, target, pairs);
            }
        }
        _ => {}
    }
}
