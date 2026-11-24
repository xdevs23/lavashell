// SPDX-License-Identifier: GPL-3.0-only
use super::*;
use lavashell_error_chain::next_step::{NamesNextStep, NextStep};
use std::error::Error;

struct Window;

impl RendererTarget for Window {
    type Renderer = ();
}

struct Printer;

impl RendererTarget for Printer {
    type Renderer = ();
}

#[derive(Debug, thiserror::Error)]
#[error("the test device is lost")]
struct DeviceLost;

#[derive(Debug, thiserror::Error)]
#[error("the test renderer does not draw on the window")]
struct WindowRefused(#[source] DeviceLost);

impl NamesNextStep for WindowRefused {
    fn next_step(&self) -> NextStep {
        NextStep::UpdateGraphicsDriver
    }
}

struct RefusingRenderer;

impl RendererImplementation<Window> for RefusingRenderer {
    fn renderer_for(&self, _: Window) -> Result<(), RendererFailure> {
        Err(RendererFailure::of(WindowRefused(DeviceLost)))
    }
}

struct AcceptingRenderer;

impl RendererImplementation<Window> for AcceptingRenderer {
    fn renderer_for(&self, _: Window) -> Result<(), RendererFailure> {
        Ok(())
    }
}

#[test]
fn the_first_renderer_registered_for_a_target_is_chosen_for_it() {
    let mut store = Store::default();
    add_renderer(&mut store, Arc::new(RefusingRenderer));
    add_renderer(&mut store, Arc::new(AcceptingRenderer));

    let chosen = first_registered_renderer::<Window>(&store);

    assert!(chosen.is_some_and(|renderer| renderer.renderer_for(Window).is_err()));
    assert!(first_registered_renderer::<Printer>(&store).is_none());
}

#[test]
fn a_refusal_keeps_the_cause_of_the_renderer_and_its_next_step() {
    let failure = RefusingRenderer.renderer_for(Window).err();

    assert_eq!(
        failure.as_ref().map(NamesNextStep::next_step),
        Some(NextStep::UpdateGraphicsDriver)
    );
    assert_eq!(
        failure.as_ref().map(ToString::to_string).as_deref(),
        Some("the test renderer does not draw on the window")
    );
    assert!((failure.as_ref().and_then(Error::source)).is_some_and(<dyn Error>::is::<DeviceLost>));
}
