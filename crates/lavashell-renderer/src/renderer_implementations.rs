// SPDX-License-Identifier: GPL-3.0-only
use lavashell_error_chain::erased_failure::ErasedFailure;
use lavashell_store::{
    ContenderRank, ProbeOutcome, RankedContenders, Selected, SelectionError, Store,
};
use std::sync::Arc;

pub type RendererFailure = ErasedFailure;

pub trait RendererTarget: 'static {
    type Renderer;
}

pub trait RendererImplementation<Target: RendererTarget>: Send + Sync {
    fn renderer_for(
        &self,
        target: &Target,
        registered: &Store,
    ) -> ProbeOutcome<Target::Renderer, RendererFailure>;
}

pub type SharedRendererImplementation<Target> = Arc<dyn RendererImplementation<Target>>;

pub struct RegisteredRenderers<Target: RendererTarget> {
    contenders: RankedContenders<SharedRendererImplementation<Target>>,
}

impl<Target: RendererTarget> Default for RegisteredRenderers<Target> {
    fn default() -> Self {
        Self {
            contenders: RankedContenders::default(),
        }
    }
}

impl<Target: RendererTarget> Clone for RegisteredRenderers<Target> {
    fn clone(&self) -> Self {
        Self {
            contenders: self.contenders.clone(),
        }
    }
}

impl<Target: RendererTarget> RegisteredRenderers<Target> {
    #[must_use]
    pub fn registered_in(registered: &Store) -> Self {
        registered.get::<Self>().cloned().unwrap_or_default()
    }

    pub fn select_for(
        &self,
        target: &Target,
        registered: &Store,
    ) -> Result<Selected<Target::Renderer, RendererFailure>, SelectionError<RendererFailure>> {
        (self.contenders).select(|implementation| implementation.renderer_for(target, registered))
    }
}

pub fn add_renderer<Target: RendererTarget>(
    store: &mut Store,
    name: &'static str,
    rank: ContenderRank,
    implementation: SharedRendererImplementation<Target>,
) {
    store.layer(|renderers: &mut RegisteredRenderers<Target>| {
        renderers.contenders.push(name, rank, implementation);
    });
}

#[cfg(test)]
mod tests;
