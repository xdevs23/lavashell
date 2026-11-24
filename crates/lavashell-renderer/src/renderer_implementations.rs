// SPDX-License-Identifier: GPL-3.0-only
use lavashell_error_chain::next_step::{NamesNextStep, NextStep};
use lavashell_store::Store;
use std::error::Error;
use std::fmt;
use std::sync::Arc;

pub trait RendererCause: Error + NamesNextStep + Send + Sync + 'static {}

impl<E: Error + NamesNextStep + Send + Sync + 'static> RendererCause for E {}

#[derive(Debug)]
pub struct RendererFailure {
    cause: Box<dyn RendererCause>,
}

impl RendererFailure {
    pub fn of(cause: impl RendererCause) -> Self {
        Self {
            cause: Box::new(cause),
        }
    }
}

impl fmt::Display for RendererFailure {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        fmt::Display::fmt(&self.cause, formatter)
    }
}

impl Error for RendererFailure {
    fn source(&self) -> Option<&(dyn Error + 'static)> {
        self.cause.source()
    }
}

impl NamesNextStep for RendererFailure {
    fn next_step(&self) -> NextStep {
        self.cause.next_step()
    }
}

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
