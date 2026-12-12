// SPDX-License-Identifier: GPL-3.0-only
use super::*;

#[test]
fn a_closed_surface_needs_no_frame_and_wakes_nothing() -> TestResult {
    let mut script = Script::opened(Redraw::OnChange)?;
    let first = script.compose_at(0, wants(ViewState::Changed, Some(ms(50)))?)?;
    assert!(
        script
            .at(1, SchedulerInput::Closed(script.window))
            .is_empty()
    );
    assert_eq!(script.next_wake_at(1), None);
    assert!(
        script
            .at(2, rendered(first, FrameOutcome::Stale, ms(2))?)
            .is_empty()
    );
    assert!(script.at(3, display_ready()?).is_empty());
    Ok(())
}

#[test]
fn a_closed_surface_ignores_later_reports() -> TestResult {
    let mut script = Script::opened(Redraw::Continuous)?;
    assert!(
        script
            .at(0, SchedulerInput::Closed(script.window))
            .is_empty()
    );
    assert!(script.at(1, output_refresh(Some(ms(16)))?).is_empty());
    assert!(script.at(1, published(Some(ms(40)))?).is_empty());
    assert!(
        script
            .at(1, wants(ViewState::Changed, Some(ms(50)))?)
            .is_empty()
    );
    assert_eq!(script.next_wake_at(1), None);
    Ok(())
}
