// SPDX-License-Identifier: GPL-3.0-only
use lavashell_reachability_facts::{
    Body, CrateFacts, ImplItem, ItemKey, MacroFacts, PublicApi, TraitImpl, TypeFacts,
};
use std::collections::{HashMap, HashSet};

#[derive(Clone, Copy)]
pub(crate) struct Implementation<'facts> {
    pub trait_impl: &'facts TraitImpl,
    pub item: &'facts ImplItem,
}

pub(crate) struct Index<'facts> {
    pub crates: &'facts [CrateFacts],
    pub bodies: HashMap<&'facts ItemKey, &'facts Body>,
    pub evaluated_with: HashMap<&'facts ItemKey, Vec<&'facts ItemKey>>,
    pub impls_by_trait_item: HashMap<&'facts ItemKey, Vec<Implementation<'facts>>>,
    pub impls_by_self_type: HashMap<&'facts ItemKey, Vec<Implementation<'facts>>>,
    pub types: HashMap<&'facts ItemKey, &'facts TypeFacts>,
    pub workspace_traits: HashSet<&'facts ItemKey>,
    pub exported_traits: HashSet<&'facts ItemKey>,
    pub nameable_types: HashSet<&'facts ItemKey>,
    pub public_types: HashSet<&'facts ItemKey>,
    pub macros: HashMap<&'facts ItemKey, &'facts MacroFacts>,
}

impl<'facts> Index<'facts> {
    pub fn of(crates: &'facts [CrateFacts]) -> Self {
        let mut index = Self {
            crates,
            bodies: HashMap::new(),
            evaluated_with: HashMap::new(),
            impls_by_trait_item: HashMap::new(),
            impls_by_self_type: HashMap::new(),
            types: HashMap::new(),
            workspace_traits: HashSet::new(),
            exported_traits: HashSet::new(),
            nameable_types: HashSet::new(),
            public_types: HashSet::new(),
            macros: HashMap::new(),
        };
        for facts in crates {
            index.add(facts);
        }
        index
    }

    fn add(&mut self, facts: &'facts CrateFacts) {
        for body in &facts.bodies {
            let _previous = self.bodies.insert(&body.key, body);
            if let Some(owner) = &body.evaluated_with {
                self.evaluated_with
                    .entry(owner)
                    .or_default()
                    .push(&body.key);
            }
        }
        for trait_impl in &facts.trait_impls {
            for item in &trait_impl.items {
                let implementation = Implementation { trait_impl, item };
                self.impls_by_trait_item
                    .entry(&item.trait_item)
                    .or_default()
                    .push(implementation);
                if let Some(self_type) = &trait_impl.self_type {
                    self.impls_by_self_type
                        .entry(self_type)
                        .or_default()
                        .push(implementation);
                }
            }
        }
        self.types
            .extend((facts.types.iter()).map(|facts| (&facts.key, facts)));
        self.workspace_traits.extend(&facts.traits);
        self.macros
            .extend((facts.macros.iter()).map(|facts| (&facts.key, facts)));
        if let Some(PublicApi {
            traits,
            nameable_types,
            obtainable_types,
            ..
        }) = &facts.public_api
        {
            self.exported_traits.extend(traits);
            self.nameable_types.extend(nameable_types);
            self.public_types.extend(nameable_types);
            self.public_types.extend(obtainable_types);
        }
    }

    pub fn callable_outside_workspace(&self, trait_key: &ItemKey) -> bool {
        !self.workspace_traits.contains(trait_key) || self.exported_traits.contains(trait_key)
    }

    fn is_public_definition(&self, definition: &ItemKey) -> bool {
        if self.types.contains_key(definition) {
            self.public_types.contains(definition)
        } else if self.workspace_traits.contains(definition) {
            self.exported_traits.contains(definition)
        } else {
            true
        }
    }

    pub fn callable_by_consumers(&self, trait_impl: &TraitImpl) -> bool {
        self.callable_outside_workspace(&trait_impl.trait_key)
            && (trait_impl.header_definitions.iter())
                .all(|definition| self.is_public_definition(definition))
    }

    pub fn evaluated_with(&self, owner: &ItemKey) -> &[&'facts ItemKey] {
        self.evaluated_with.get(owner).map_or(&[], Vec::as_slice)
    }

    pub fn implementations_of(&self, trait_item: &ItemKey) -> &[Implementation<'facts>] {
        self.impls_by_trait_item
            .get(trait_item)
            .map_or(&[], Vec::as_slice)
    }

    pub fn implementations_for(&self, self_type: &ItemKey) -> &[Implementation<'facts>] {
        self.impls_by_self_type
            .get(self_type)
            .map_or(&[], Vec::as_slice)
    }

    pub fn public_apis(&self) -> impl Iterator<Item = &'facts PublicApi> {
        (self.crates.iter()).filter_map(|facts| facts.public_api.as_ref())
    }
}
