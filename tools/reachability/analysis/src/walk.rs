// SPDX-License-Identifier: GPL-3.0-only
use crate::index::Index;
use lavashell_reachability_facts::{
    Body, BodyKind, CodeOrigin, ConstEvaluationUses, ItemKey, SourceLocation, Uses, VariantFacts,
    VtableEntry,
};
use std::collections::{HashMap, HashSet};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Reach {
    CompileTime,
    Runtime,
}

impl Reach {
    fn exceeds(self, reached: Option<Self>) -> bool {
        matches!(
            (self, reached),
            (_, None) | (Self::Runtime, Some(Self::CompileTime))
        )
    }
}

struct Walk<'index, 'facts> {
    index: &'index Index<'facts>,
    reached: HashMap<&'facts ItemKey, Reach>,
    called_trait_items: HashMap<&'facts ItemKey, Reach>,
    virtual_calls: HashSet<&'facts ItemKey>,
    vtables: HashMap<&'facts ItemKey, HashSet<&'facts ItemKey>>,
    live_types: HashSet<&'facts ItemKey>,
    constructed_variants: HashSet<&'facts ItemKey>,
    expanded_macros: HashSet<&'facts ItemKey>,
    pending: Vec<(&'facts ItemKey, Reach)>,
}

pub(crate) struct FunctionVerdict<'facts> {
    pub name: &'facts str,
    pub location: &'facts SourceLocation,
    pub reached: bool,
}

pub(crate) struct VariantVerdict<'facts> {
    pub variant: &'facts VariantFacts,
    pub constructed: bool,
    pub reads: Vec<&'facts SourceLocation>,
}

pub(crate) struct RunVerdicts<'facts> {
    pub functions: Vec<FunctionVerdict<'facts>>,
    pub variants: Vec<VariantVerdict<'facts>>,
}

impl<'facts> RunVerdicts<'facts> {
    pub fn of(index: &Index<'facts>) -> Self {
        let mut walk = Walk {
            index,
            reached: HashMap::new(),
            called_trait_items: HashMap::new(),
            virtual_calls: HashSet::new(),
            vtables: HashMap::new(),
            live_types: HashSet::new(),
            constructed_variants: HashSet::new(),
            expanded_macros: HashSet::new(),
            pending: Vec::new(),
        };
        walk.start();
        walk.run();
        walk.verdicts()
    }
}

impl<'facts> Walk<'_, 'facts> {
    fn start(&mut self) {
        let index = self.index;
        for facts in index.crates {
            for entry in &facts.entry_points {
                self.reach(entry, Reach::Runtime);
            }
            for body in &facts.bodies {
                let always_evaluated = match body.kind {
                    BodyKind::UnnamedConstant => true,
                    BodyKind::ConstantExpression => body.evaluated_with.is_none(),
                    BodyKind::Function
                    | BodyKind::Closure
                    | BodyKind::Constant
                    | BodyKind::Static => false,
                };
                if always_evaluated {
                    self.reach(&body.key, Reach::CompileTime);
                }
            }
            for trait_impl in &facts.trait_impls {
                if index.callable_by_consumers(trait_impl) {
                    for item in &trait_impl.items {
                        self.reach(&item.item, Reach::Runtime);
                    }
                }
            }
        }
        for api in index.public_apis() {
            for item in &api.items {
                self.reach(item, Reach::Runtime);
            }
            for live in api.nameable_types.iter().chain(&api.obtainable_types) {
                self.make_live(live);
            }
            for expanded in &api.macros {
                self.expand_macro(expanded);
            }
        }
    }

    fn run(&mut self) {
        while let Some((key, reach)) = self.pending.pop() {
            let index = self.index;
            if let Some(body) = index.bodies.get(key).copied() {
                self.follow(&body.uses, reach);
            }
            for evaluated in index.evaluated_with(key) {
                self.reach(evaluated, Reach::CompileTime);
            }
        }
    }

    fn follow(&mut self, uses: &'facts Uses, reach: Reach) {
        for item in &uses.compile_time_items {
            self.reach(item, Reach::CompileTime);
        }
        match reach {
            Reach::Runtime => self.follow_at_runtime(uses),
            Reach::CompileTime => self.follow_in_const_evaluation(&uses.const_evaluation),
        }
    }

    fn follow_at_runtime(&mut self, uses: &'facts Uses) {
        for item in &uses.items {
            self.reach(item, Reach::Runtime);
        }
        for trait_item in &uses.trait_items {
            self.call_trait_item(trait_item, Reach::Runtime);
        }
        for trait_item in &uses.virtual_calls {
            self.call_virtually(trait_item);
        }
        for entry in &uses.vtable_entries {
            self.add_vtable_entry(entry);
        }
        for live in &uses.types {
            self.make_live(live);
        }
        self.constructed_variants.extend(&uses.variants);
    }

    fn follow_in_const_evaluation(&mut self, uses: &'facts ConstEvaluationUses) {
        for item in &uses.items {
            self.reach(item, Reach::CompileTime);
        }
        for trait_item in &uses.trait_items {
            self.call_trait_item(trait_item, Reach::CompileTime);
        }
    }

    fn reach(&mut self, key: &'facts ItemKey, reach: Reach) {
        let known = self.index.bodies.contains_key(key) || self.index.types.contains_key(key);
        if known && reach.exceeds(self.reached.get(key).copied()) {
            let _previous = self.reached.insert(key, reach);
            self.pending.push((key, reach));
        }
    }

    fn call_trait_item(&mut self, trait_item: &'facts ItemKey, reach: Reach) {
        if !reach.exceeds(self.called_trait_items.get(trait_item).copied()) {
            return;
        }
        let _previous = self.called_trait_items.insert(trait_item, reach);
        self.reach(trait_item, reach);
        let index = self.index;
        for implementation in index.implementations_of(trait_item) {
            let live = (implementation.trait_impl.self_type.as_ref())
                .is_none_or(|self_type| self.live_types.contains(self_type));
            if live {
                self.reach(&implementation.item.item, reach);
            }
        }
    }

    fn call_virtually(&mut self, trait_item: &'facts ItemKey) {
        if !self.virtual_calls.insert(trait_item) {
            return;
        }
        let implementations: Vec<&'facts ItemKey> = (self.vtables.get(trait_item))
            .map(|entries| entries.iter().copied().collect())
            .unwrap_or_default();
        for implementation in implementations {
            self.reach(implementation, Reach::Runtime);
        }
    }

    fn add_vtable_entry(&mut self, entry: &'facts VtableEntry) {
        if self.index.callable_outside_workspace(&entry.trait_key) {
            self.reach(&entry.implementation, Reach::Runtime);
            return;
        }
        let _added =
            (self.vtables.entry(&entry.trait_item).or_default()).insert(&entry.implementation);
        if self.virtual_calls.contains(&entry.trait_item) {
            self.reach(&entry.implementation, Reach::Runtime);
        }
    }

    fn make_live(&mut self, live: &'facts ItemKey) {
        if !self.live_types.insert(live) {
            return;
        }
        self.reach(live, Reach::CompileTime);
        let index = self.index;
        if let Some(facts) = index.types.get(live) {
            for field_type in &facts.field_types {
                self.make_live(field_type);
            }
            if let Some(destructor) = &facts.destructor {
                self.reach(destructor, Reach::Runtime);
            }
        }
        for implementation in index.implementations_for(live) {
            if let Some(reach) = self.called_trait_items.get(&implementation.item.trait_item) {
                self.reach(&implementation.item.item, *reach);
            }
        }
    }

    fn expand_macro(&mut self, expanded: &'facts ItemKey) {
        if !self.expanded_macros.insert(expanded) {
            return;
        }
        if let Some(facts) = self.index.macros.get(expanded).copied() {
            self.follow(&facts.uses, Reach::Runtime);
            for nested in &facts.macros {
                self.expand_macro(nested);
            }
        }
    }

    fn verdicts(&self) -> RunVerdicts<'facts> {
        let index = self.index;
        let written = (index.crates.iter())
            .flat_map(|facts| &facts.bodies)
            .filter(|body| body.origin == CodeOrigin::Written);
        let functions = (written.clone())
            .filter(|body| body.kind == BodyKind::Function)
            .filter_map(|body| {
                Some(FunctionVerdict {
                    name: &body.name,
                    location: body.location.as_ref()?,
                    reached: self.reached.contains_key(&body.key),
                })
            })
            .collect();
        let handling: Vec<&'facts Body> = written
            .filter(|body| self.reached.contains_key(&body.key))
            .collect();
        let variants = (index.crates.iter())
            .flat_map(|facts| &facts.types)
            .filter(|facts| facts.origin == CodeOrigin::Written)
            .flat_map(|facts| {
                let nameable = index.nameable_types.contains(&facts.key);
                (facts.variants.iter()).map(move |variant| (variant, nameable))
            })
            .map(|(variant, nameable)| VariantVerdict {
                variant,
                constructed: nameable || self.constructed_variants.contains(&variant.key),
                reads: (handling.iter())
                    .flat_map(|body| &body.variant_reads)
                    .filter(|read| read.variant == variant.key)
                    .map(|read| &read.location)
                    .collect(),
            })
            .collect();
        RunVerdicts {
            functions,
            variants,
        }
    }
}
