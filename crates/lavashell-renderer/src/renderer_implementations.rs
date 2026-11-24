// SPDX-License-Identifier: GPL-3.0-only
use lavashell_error_chain::erased_failure::ErasedFailure;
use lavashell_store::Store;
use std::sync::Arc;

pub type RendererFailure = ErasedFailure;

pub trait RendererTarget: 'static {
    type Renderer;
}

pub trait RendererImplementation<Target: RendererTarget>: Send + Sync {
    fn renderer_for(&self, target: Target) -> Result<Target::Renderer, RendererFailure>;
}

pub type SharedRendererImplementation<Target> = Arc<dyn RendererImplementation<Target>>;

struct RendererLayer<Target: RendererTarget> {
    implementations: Vec<SharedRendererImplementation<Target>>,
}

impl<Target: RendererTarget> Default for RendererLayer<Target> {
    fn default() -> Self {
        Self {
            implementations: Vec::new(),
        }
    }
}

pub fn add_renderer<Target: RendererTarget>(
    store: &mut Store,
    implementation: SharedRendererImplementation<Target>,
) {
    store.layer(|layer: &mut RendererLayer<Target>| layer.implementations.push(implementation));
}

#[must_use]
pub fn first_registered_renderer<Target: RendererTarget>(
    store: &Store,
) -> Option<SharedRendererImplementation<Target>> {
    let layer = store.get::<RendererLayer<Target>>()?;
    layer.implementations.first().cloned()
}

#[cfg(test)]
mod tests;
