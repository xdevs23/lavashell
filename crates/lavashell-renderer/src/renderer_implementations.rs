// SPDX-License-Identifier: GPL-3.0-only
use lavashell_error_chain::erased_failure::ErasedFailure;
use lavashell_store::{
    ContenderLayer, ContenderRank, ProbeOutcome, Selected, SelectionError, Store,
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
        registered: &Arc<Store>,
    ) -> ProbeOutcome<Target::Renderer, RendererFailure>;
}

pub type SharedRendererImplementation<Target> = Arc<dyn RendererImplementation<Target>>;

pub fn add_renderer<Target: RendererTarget>(
    store: &mut Store,
    name: &'static str,
    rank: ContenderRank,
    implementation: SharedRendererImplementation<Target>,
) {
    ContenderLayer::register(store, name, rank, implementation);
}

pub fn select_renderer<Target: RendererTarget>(
    target: &Target,
    registered: &Arc<Store>,
) -> Result<Selected<Target::Renderer, RendererFailure>, SelectionError<RendererFailure>> {
    ContenderLayer::<SharedRendererImplementation<Target>>::select_from(
        registered,
        |implementation| implementation.renderer_for(target, registered),
    )
}

#[cfg(test)]
mod tests;
