// SPDX-License-Identifier: GPL-3.0-only
use crate::{Fonts, Painter};
use lavashell_error_chain::message_chain;
use lavashell_error_chain::next_step::{NamesNextStep, NextStep};
use lavashell_store::Store;
use std::error::Error;
use std::fmt;

#[derive(Debug, thiserror::Error)]
pub enum RendererFailure {
    #[error("the renderer cannot start: {0}")]
    Start(RendererFailureCause),
    #[error("the started renderer cannot hand out a painter: {0}")]
    Painter(RendererFailureCause),
}

impl NamesNextStep for RendererFailure {
    fn next_step(&self) -> NextStep {
        match self {
            Self::Start(cause) | Self::Painter(cause) => cause.next_step,
        }
    }
}

#[derive(Debug)]
pub struct RendererFailureCause {
    message_chain: String,
    next_step: NextStep,
}

impl RendererFailureCause {
    pub fn of(error: &(impl Error + NamesNextStep)) -> Self {
        Self {
            message_chain: message_chain(error),
            next_step: error.next_step(),
        }
    }
}

impl fmt::Display for RendererFailureCause {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(&self.message_chain)
    }
}

pub struct Offscreen;

pub trait RendererImplementation<Target>: Send {
    fn start(&self, target: Target) -> Result<Box<dyn StartedRenderer>, RendererFailure>;
}

pub trait StartedRenderer {
    fn painter(&self, fonts: &Fonts) -> Result<Painter, RendererFailure>;
}

struct RendererLayer<Target> {
    implementations: Vec<Box<dyn RendererImplementation<Target>>>,
}

impl<Target> Default for RendererLayer<Target> {
    fn default() -> Self {
        Self {
            implementations: Vec::new(),
        }
    }
}

pub fn add_renderer<Target: 'static>(
    store: &mut Store,
    implementation: Box<dyn RendererImplementation<Target>>,
) {
    store.layer(|layer: &mut RendererLayer<Target>| layer.implementations.push(implementation));
}

pub fn registered_renderers<Target: 'static>(
    store: &Store,
) -> impl Iterator<Item = &dyn RendererImplementation<Target>> {
    (store.get::<RendererLayer<Target>>().into_iter())
        .flat_map(|layer| layer.implementations.iter().map(Box::as_ref))
}

#[cfg(test)]
mod tests;
