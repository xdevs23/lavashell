// SPDX-License-Identifier: GPL-3.0-only
// https://rustc-dev-guide.rust-lang.org/mir/index.html
use super::collector::{Evaluation, UseCollector};
use rustc_middle::mir::visit::{PlaceContext, Visitor};
use rustc_middle::mir::{
    self, AggregateKind, BasicBlock, CastKind, Const, ConstOperand, Local, Location, Operand,
    Place, ProjectionElem, Rvalue, START_BLOCK, Statement, StatementKind, Terminator,
    TerminatorKind,
};
use rustc_middle::ty::adjustment::PointerCoercion;
use rustc_middle::ty::{self, AdtDef};
use rustc_span::Span;
use rustc_span::def_id::DefId;
use std::collections::{BTreeMap, HashMap};

struct ReadSite {
    variant: DefId,
    location: Location,
    span: Span,
    only_this_variant: bool,
}

struct MirUses<'collector, 'run, 'body, 'tcx> {
    collector: &'collector mut UseCollector<'run, 'tcx>,
    body: &'body mir::Body<'tcx>,
    discriminants: HashMap<Local, AdtDef<'tcx>>,
    reads: Vec<ReadSite>,
    constructions: Vec<(DefId, Location)>,
}

pub(super) fn collect_uses<'tcx>(
    collector: &mut UseCollector<'_, 'tcx>,
    body: &mir::Body<'tcx>,
) -> Vec<(DefId, Span)> {
    let mut uses = MirUses {
        discriminants: discriminant_locals(collector, body),
        collector,
        body,
        reads: Vec::new(),
        constructions: Vec::new(),
    };
    uses.collect();
    uses.finish()
}

fn discriminant_locals<'tcx>(
    collector: &UseCollector<'_, 'tcx>,
    body: &mir::Body<'tcx>,
) -> HashMap<Local, AdtDef<'tcx>> {
    let mut locals = HashMap::new();
    for block in body.basic_blocks.iter() {
        for statement in &block.statements {
            if let StatementKind::Assign(assignment) = &statement.kind
                && let (target, Rvalue::Discriminant(place)) = &**assignment
                && let Some(local) = target.as_local()
                && let ty::Adt(adt, _) = place.ty(&body.local_decls, collector.tcx()).ty.kind()
                && adt.is_enum()
            {
                let _previous = locals.insert(local, *adt);
            }
        }
    }
    locals
}

impl<'tcx> MirUses<'_, '_, '_, 'tcx> {
    fn collect(&mut self) {
        for declaration in &self.body.local_decls {
            self.collector.use_types_in(declaration.ty);
        }
        let body = self.body;
        for block in self.reachable_blocks() {
            self.visit_basic_block_data(block, &body.basic_blocks[block]);
        }
    }

    fn finish(self) -> Vec<(DefId, Span)> {
        let dominators = self.body.basic_blocks.dominators();
        for (variant, location) in &self.constructions {
            let copied = self.reads.iter().any(|read| {
                read.only_this_variant
                    && read.variant == *variant
                    && read.location.dominates(*location, dominators)
            });
            if !copied {
                let _added = self.collector.used.variants.insert(*variant);
            }
        }
        (self.reads.into_iter())
            .map(|read| (read.variant, read.span))
            .collect()
    }

    fn reachable_blocks(&self) -> Vec<BasicBlock> {
        let blocks = &self.body.basic_blocks;
        let mut reached = vec![false; blocks.len()];
        let mut order = Vec::new();
        let mut pending = vec![START_BLOCK];
        while let Some(block) = pending.pop() {
            if std::mem::replace(&mut reached[block.index()], true) {
                continue;
            }
            order.push(block);
            let terminator = blocks[block].terminator();
            let collector = &self.collector;
            match &terminator.kind {
                TerminatorKind::SwitchInt {
                    discr: Operand::Constant(constant),
                    targets,
                } => match constant
                    .const_
                    .try_eval_bits(collector.tcx(), collector.typing_env)
                {
                    Some(bits) => pending.push(targets.target_for_value(bits)),
                    None => pending.extend(terminator.successors()),
                },
                _ => pending.extend(terminator.successors()),
            }
        }
        order
    }

    fn record_constructions(&mut self, location: Location) {
        let constructed = std::mem::take(&mut self.collector.constructed);
        self.constructions
            .extend(constructed.into_iter().map(|variant| (variant, location)));
    }

    fn read_variant(&mut self, adt: AdtDef<'tcx>, read: ReadSite) {
        let _added = self.collector.used.types.insert(adt.did());
        self.reads.push(read);
    }
}

impl<'tcx> Visitor<'tcx> for MirUses<'_, '_, '_, 'tcx> {
    fn visit_const_operand(&mut self, constant: &ConstOperand<'tcx>, location: Location) {
        let collector = &mut *self.collector;
        collector.use_types_in(constant.const_.ty());
        match constant.const_ {
            Const::Ty(_, value) => {
                if let ty::ConstKind::Alias(_, alias) = value.kind() {
                    let definition = match alias.kind {
                        ty::AliasConstKind::Projection { def_id }
                        | ty::AliasConstKind::Inherent { def_id }
                        | ty::AliasConstKind::Free { def_id }
                        | ty::AliasConstKind::Anon { def_id } => def_id,
                    };
                    collector.use_constant(definition, alias.args, Evaluation::Runtime);
                }
            }
            Const::Unevaluated(unevaluated, _) => {
                if unevaluated.promoted.is_none() {
                    collector.use_constant(unevaluated.def, unevaluated.args, Evaluation::Runtime);
                }
            }
            Const::Val(value, ty) => collector.use_value(value, ty),
        }
        if let ty::FnDef(definition, arguments) = constant.const_.ty().kind() {
            let arguments = collector
                .tcx()
                .instantiate_bound_regions_with_erased(*arguments);
            collector.use_function(*definition, arguments);
        }
        self.super_const_operand(constant, location);
    }

    fn visit_rvalue(&mut self, rvalue: &Rvalue<'tcx>, location: Location) {
        let collector = &mut *self.collector;
        match rvalue {
            Rvalue::Aggregate(kind, _) => match **kind {
                AggregateKind::Adt(definition, variant, ..) => {
                    let adt = collector.tcx().adt_def(definition);
                    if adt.is_enum() {
                        collector.construct(adt, adt.variant(variant).def_id);
                    } else {
                        let _added = collector.used.types.insert(definition);
                    }
                }
                AggregateKind::Closure(definition, _)
                | AggregateKind::Coroutine(definition, _)
                | AggregateKind::CoroutineClosure(definition, _) => {
                    let _added = collector.used.items.insert(definition);
                }
                AggregateKind::Array(_) | AggregateKind::Tuple | AggregateKind::RawPtr(..) => {}
            },
            Rvalue::Cast(
                CastKind::PointerCoercion(PointerCoercion::Unsize, _),
                operand,
                target,
            ) => {
                let source = operand.ty(self.body, collector.tcx());
                collector.use_unsizing(source, *target);
            }
            Rvalue::ThreadLocalRef(definition) => {
                let _added = collector.used.items.insert(*definition);
            }
            _ => {}
        }
        self.super_rvalue(rvalue, location);
    }

    fn visit_place(&mut self, place: &Place<'tcx>, context: PlaceContext, location: Location) {
        for (base, projection) in place.iter_projections() {
            if let ProjectionElem::Downcast(_, variant) = projection
                && let ty::Adt(adt, _) = base
                    .ty(&self.body.local_decls, self.collector.tcx())
                    .ty
                    .kind()
                && adt.is_enum()
            {
                let read = ReadSite {
                    variant: adt.variant(variant).def_id,
                    location,
                    span: self.body.source_info(location).span,
                    only_this_variant: true,
                };
                self.read_variant(*adt, read);
            }
        }
        self.super_place(place, context, location);
    }

    fn visit_statement(&mut self, statement: &Statement<'tcx>, location: Location) {
        if let StatementKind::SetDiscriminant {
            place,
            variant_index,
        } = &statement.kind
            && let ty::Adt(adt, _) = place
                .ty(&self.body.local_decls, self.collector.tcx())
                .ty
                .kind()
            && adt.is_enum()
        {
            self.collector
                .construct(*adt, adt.variant(*variant_index).def_id);
        }
        self.super_statement(statement, location);
        self.record_constructions(location);
    }

    fn visit_terminator(&mut self, terminator: &Terminator<'tcx>, location: Location) {
        if let TerminatorKind::Call {
            func: Operand::Constant(callee),
            ..
        }
        | TerminatorKind::TailCall {
            func: Operand::Constant(callee),
            ..
        } = &terminator.kind
            && let ty::FnDef(definition, arguments) = callee.const_.ty().kind()
        {
            let arguments =
                (self.collector.tcx()).instantiate_bound_regions_with_erased(*arguments);
            self.collector.use_call(*definition, arguments);
        }
        if let TerminatorKind::SwitchInt {
            discr: Operand::Copy(place) | Operand::Move(place),
            targets,
        } = &terminator.kind
            && let Some(local) = place.as_local()
            && let Some(adt) = self.discriminants.get(&local).copied()
        {
            let variants: HashMap<u128, DefId> = (adt.discriminants(self.collector.tcx()))
                .map(|(variant, discriminant)| (discriminant.val, adt.variant(variant).def_id))
                .collect();
            let mut by_target: BTreeMap<BasicBlock, Vec<DefId>> = BTreeMap::new();
            for (value, target) in targets.iter() {
                if let Some(variant) = variants.get(&value) {
                    by_target.entry(target).or_default().push(*variant);
                }
            }
            for (target, handled) in &by_target {
                let start = Location {
                    block: *target,
                    statement_index: 0,
                };
                let only_this_variant = handled.len() == 1 && *target != targets.otherwise();
                for variant in handled {
                    let read = ReadSite {
                        variant: *variant,
                        location: start,
                        span: self.body.source_info(start).span,
                        only_this_variant,
                    };
                    self.read_variant(adt, read);
                }
            }
        }
        self.super_terminator(terminator, location);
        self.record_constructions(location);
    }
}
