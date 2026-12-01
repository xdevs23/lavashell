// SPDX-License-Identifier: GPL-3.0-only

mod host_local;
mod report;

#[cfg(any(test, feature = "test-support"))]
pub mod fixture;

pub use host_local::HostLocal;
pub use report::LocalReport;

use crate::platform::PlatformFacts;
use crate::reactive::{Derived, State};
use lavashell_ids::UniqueId;
use std::any::{Any, TypeId};
use std::cell::RefCell;
use std::collections::HashMap;
use std::mem::ManuallyDrop;
use std::rc::Rc;
use std::sync::OnceLock;

pub struct Local<T> {
    fallback: Fallback<T>,
    id: ManuallyDrop<OnceLock<UniqueId>>,
}

enum Fallback<T> {
    Declared(fn() -> T),
    Platform(fn(&PlatformFacts) -> T),
    Following(fn(&RootLocals) -> T),
}

impl<T> Local<T> {
    pub const fn new(default: fn() -> T) -> Self {
        Self::falling_back_to(Fallback::Declared(default))
    }

    pub const fn platform(read: fn(&PlatformFacts) -> T) -> Self {
        Self::falling_back_to(Fallback::Platform(read))
    }

    pub const fn following(read: fn(&RootLocals) -> T) -> Self {
        Self::falling_back_to(Fallback::Following(read))
    }

    const fn falling_back_to(fallback: Fallback<T>) -> Self {
        Self {
            fallback,
            id: ManuallyDrop::new(OnceLock::new()),
        }
    }
}

impl<T: 'static> Local<T> {
    fn key(&'static self) -> LocalKey {
        LocalKey {
            id: self.id.get_or_init(UniqueId::new).clone(),
            value: TypeId::of::<T>(),
        }
    }
}

impl<T: Clone + PartialEq + 'static> Local<T> {
    fn fallback_following(
        &'static self,
        roots: &RootValues,
        platform: &State<PlatformFacts>,
    ) -> Box<dyn Fn() -> T> {
        match self.fallback {
            Fallback::Declared(default) => Box::new(default),
            Fallback::Platform(read) => {
                let selected = platform.select(read);
                Box::new(move || selected.get())
            }
            Fallback::Following(read) => {
                let locals = RootLocals {
                    roots: roots.clone(),
                };
                Box::new(move || read(&locals))
            }
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct LocalKey {
    id: UniqueId,
    value: TypeId,
}

pub struct RootLocals {
    roots: RootValues,
}

impl RootLocals {
    pub fn get<S: Clone + PartialEq + 'static>(&self, local: &'static HostLocal<S>) -> S {
        self.roots.value(local).get()
    }

    pub fn platform<S>(&self, read: impl FnOnce(&PlatformFacts) -> S) -> S {
        let platform = self.roots.0.borrow().platform.clone();
        platform.with(read)
    }
}

pub(crate) struct ViewRoots(RootValues);

impl ViewRoots {
    pub(crate) fn new(platform: PlatformFacts) -> Self {
        Self(RootValues(Rc::new(RefCell::new(Roots {
            platform: State::new(platform),
            values: HashMap::new(),
        }))))
    }

    pub(crate) fn handle(&self) -> RootValues {
        self.0.clone()
    }

    pub(crate) fn value<T: Clone + PartialEq + 'static>(
        &self,
        key: &'static Local<T>,
    ) -> Derived<T> {
        self.0.value(key)
    }

    pub(crate) fn provide<T: Clone + PartialEq + 'static>(&self, key: &'static Local<T>, value: T) {
        self.0.root(key).provided.set_if_changed(Some(value));
    }

    pub(crate) fn withdraw<T: Clone + PartialEq + 'static>(&self, local: &'static HostLocal<T>) {
        self.0.root(local).provided.set_if_changed(None);
    }

    pub(crate) fn platform(&self) -> PlatformFacts {
        self.0.0.borrow().platform.peek()
    }

    pub(crate) fn set_platform(&self, platform: PlatformFacts) {
        let state = self.0.0.borrow().platform.clone();
        state.set_if_changed(platform);
    }

    #[cfg(any(test, feature = "test-support"))]
    pub(crate) fn provided<T: Clone + PartialEq + 'static>(
        &self,
        local: &'static HostLocal<T>,
    ) -> Option<T> {
        self.0.root(local).provided.peek()
    }

    #[cfg(any(test, feature = "test-support"))]
    pub(crate) fn watch(&self) -> fixture::RootsWatch {
        fixture::RootsWatch::new(Rc::downgrade(&self.0.0))
    }
}

impl Drop for ViewRoots {
    fn drop(&mut self) {
        let values = std::mem::take(&mut self.0.0.borrow_mut().values);
        drop(values);
    }
}

#[derive(Clone)]
pub(crate) struct RootValues(Rc<RefCell<Roots>>);

struct Roots {
    platform: State<PlatformFacts>,
    values: HashMap<LocalKey, Box<dyn Any>>,
}

#[derive(Clone)]
struct RootValue<T> {
    provided: State<Option<T>>,
    value: Derived<T>,
}

impl RootValues {
    fn value<T: Clone + PartialEq + 'static>(&self, key: &'static Local<T>) -> Derived<T> {
        self.root(key).value
    }

    fn root<T: Clone + PartialEq + 'static>(&self, key: &'static Local<T>) -> RootValue<T> {
        let id = key.key();
        let stored = (self.0.borrow().values.get(&id))
            .and_then(|stored| stored.downcast_ref::<RootValue<T>>())
            .cloned();
        if let Some(root) = stored {
            return root;
        }
        let platform = self.0.borrow().platform.clone();
        let fallback = key.fallback_following(self, &platform);
        let provided = State::new(None);
        let read = provided.clone();
        let root = RootValue {
            provided,
            value: Derived::new(move || read.get().unwrap_or_else(&fallback)),
        };
        let _none_for_a_key_without_a_root_value =
            (self.0.borrow_mut().values).insert(id, Box::new(root.clone()));
        root
    }
}

#[derive(Clone)]
pub(crate) struct LocalScope {
    provided: Option<Rc<ProvidedValue>>,
    root: RootValues,
}

struct ProvidedValue {
    key: LocalKey,
    value: Box<dyn Any>,
    outer: Option<Rc<ProvidedValue>>,
}

impl LocalScope {
    pub(crate) fn root(root: RootValues) -> Self {
        Self {
            provided: None,
            root,
        }
    }

    fn with<T: 'static>(&self, key: LocalKey, value: T) -> Self {
        let provided = ProvidedValue {
            key,
            value: Box::new(value),
            outer: self.provided.clone(),
        };
        Self {
            provided: Some(Rc::new(provided)),
            root: self.root.clone(),
        }
    }

    fn nearest(&self, key: &LocalKey) -> Option<&ProvidedValue> {
        std::iter::successors(self.provided.as_deref(), |provided| {
            provided.outer.as_deref()
        })
        .find(|provided| provided.key == *key)
    }
}

pub(crate) struct LocalReader {
    scope: LocalScope,
    resolved: RefCell<HashMap<LocalKey, Box<dyn Any>>>,
}

impl LocalReader {
    pub(crate) fn new(scope: LocalScope) -> Self {
        Self {
            scope,
            resolved: RefCell::default(),
        }
    }

    pub(crate) fn scope(&self) -> &LocalScope {
        &self.scope
    }

    pub(crate) fn read<T: Clone + PartialEq + 'static>(&self, key: &'static Local<T>) -> T {
        let id = key.key();
        if let Some(value) = self
            .resolved
            .borrow()
            .get(&id)
            .and_then(|value| value.downcast_ref::<T>())
        {
            return value.clone();
        }
        let nearest = self.scope.nearest(&id);
        let provided = nearest.and_then(|provided| provided.value.downcast_ref::<T>());
        let value = provided.map_or_else(|| self.scope.root.value(key).get(), T::clone);
        let _no_earlier_resolution = self
            .resolved
            .borrow_mut()
            .insert(id, Box::new(value.clone()));
        value
    }

    pub(crate) fn open<T: 'static>(&mut self, key: &'static Local<T>, value: T) -> SavedScope {
        let key = key.key();
        let scope = self.scope.with(key.clone(), value);
        SavedScope {
            resolved: self.resolved.get_mut().remove(&key),
            scope: std::mem::replace(&mut self.scope, scope),
            key,
        }
    }

    pub(crate) fn close(&mut self, saved: SavedScope) {
        self.scope = saved.scope;
        let resolved = self.resolved.get_mut();
        let _resolution_inside_the_wrapper = match saved.resolved {
            Some(value) => resolved.insert(saved.key, value),
            None => resolved.remove(&saved.key),
        };
    }
}

pub(crate) struct SavedScope {
    key: LocalKey,
    scope: LocalScope,
    resolved: Option<Box<dyn Any>>,
}

#[cfg(test)]
mod tests;
