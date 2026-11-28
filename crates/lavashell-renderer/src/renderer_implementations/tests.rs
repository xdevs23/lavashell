// SPDX-License-Identifier: GPL-3.0-only
use super::*;
use lavashell_error_chain::next_step::{NamesNextStep, NextStep};
use std::error::Error;

struct Window;

impl RendererTarget for Window {
    type Renderer = &'static str;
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

struct LostDeviceRenderer;

impl RendererImplementation<Window> for LostDeviceRenderer {
    fn renderer_for(&self, _: &Window, _: &Store) -> ProbeOutcome<&'static str, RendererFailure> {
        ProbeOutcome::Failed(RendererFailure::of(WindowRefused(DeviceLost)))
    }
}

struct WindowRenderer;

impl RendererImplementation<Window> for WindowRenderer {
    fn renderer_for(&self, _: &Window, _: &Store) -> ProbeOutcome<&'static str, RendererFailure> {
        ProbeOutcome::Ready("drawn by the window renderer")
    }
}

#[test]
fn select_for_passes_over_a_failing_renderer_to_the_next_ready_one() {
    let mut registered = Store::default();
    add_renderer::<Window>(
        &mut registered,
        "window",
        ContenderRank::Fallback,
        Arc::new(WindowRenderer),
    );
    add_renderer::<Window>(
        &mut registered,
        "lost",
        ContenderRank::Preferred,
        Arc::new(LostDeviceRenderer),
    );

    let selected =
        RegisteredRenderers::<Window>::registered_in(&registered).select_for(&Window, &registered);

    assert!(matches!(
        selected,
        Ok(Selected { name: "window", value: "drawn by the window renderer", passed_over })
            if passed_over.iter().map(|failure| failure.name).eq(["lost"])
    ));
}

#[test]
fn a_failing_renderer_keeps_its_cause_and_its_next_step() {
    let mut registered = Store::default();
    add_renderer::<Window>(
        &mut registered,
        "lost",
        ContenderRank::Standard,
        Arc::new(LostDeviceRenderer),
    );

    let refusal = RegisteredRenderers::<Window>::registered_in(&registered)
        .select_for(&Window, &registered)
        .err();
    let failure = match &refusal {
        Some(SelectionError::NoneAvailable { failures }) => failures.first(),
        _ => None,
    };

    assert_eq!(
        refusal.as_ref().map(NamesNextStep::next_step),
        Some(NextStep::UpdateGraphicsDriver)
    );
    assert_eq!(
        failure.map(|failure| failure.error.to_string()).as_deref(),
        Some("the test renderer does not draw on the window")
    );
    assert!(
        (failure.and_then(|failure| failure.error.source()))
            .is_some_and(<dyn Error>::is::<DeviceLost>)
    );
}
