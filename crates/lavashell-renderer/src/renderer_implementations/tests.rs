// SPDX-License-Identifier: GPL-3.0-only
use super::*;

enum WindowTarget {}

#[derive(Debug, thiserror::Error)]
#[error("the test device is lost")]
struct DeviceLost;

#[derive(Debug, thiserror::Error)]
#[error("the test renderer does not start")]
struct StartRefused(#[source] DeviceLost);

impl NamesNextStep for StartRefused {
    fn next_step(&self) -> NextStep {
        NextStep::UpdateGraphicsDriver
    }
}

struct RefusingRenderer;

impl RendererImplementation<Offscreen> for RefusingRenderer {
    fn start(&self, _: Offscreen) -> Result<Box<dyn StartedRenderer>, RendererFailure> {
        Err(RendererFailure::Start(RendererFailureCause::of(
            &StartRefused(DeviceLost),
        )))
    }
}

#[test]
fn a_renderer_is_offered_only_for_the_target_it_registered_for() {
    let mut store = Store::default();
    add_renderer(&mut store, Box::new(RefusingRenderer));
    add_renderer(&mut store, Box::new(RefusingRenderer));

    assert_eq!(registered_renderers::<Offscreen>(&store).count(), 2);
    assert_eq!(registered_renderers::<WindowTarget>(&store).count(), 0);
}

#[test]
fn a_failed_start_carries_every_cause_and_the_next_step_of_the_renderer() {
    let failure = RefusingRenderer.start(Offscreen).err();

    assert!(matches!(failure, Some(RendererFailure::Start(_))));
    assert_eq!(
        failure.as_ref().map(NamesNextStep::next_step),
        Some(NextStep::UpdateGraphicsDriver)
    );
    assert_eq!(
        failure.map(message_chain).as_deref(),
        Some(
            "the renderer cannot start: the test renderer does not start: the test device is lost"
        )
    );
}
