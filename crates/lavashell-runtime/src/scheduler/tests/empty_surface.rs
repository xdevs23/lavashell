// SPDX-License-Identifier: GPL-3.0-only
use super::*;

fn empty(frame: FrameTime) -> Result<SchedulerInput, IdsExhausted> {
    rendered(frame, FrameOutcome::EmptySurface, ms(1))
}

#[test]
fn a_continuous_redraw_of_an_empty_surface_waits_without_a_wake_for_a_change_of_the_view()
-> TestResult {
    let mut script = Script::opened(Redraw::Continuous)?;
    assert!(script.at(0, output_refresh(Some(ms(10)))?).is_empty());
    let first = script.drawn_at(0, wants(ViewState::Unchanged, None)?)?;
    assert!(script.at(1, empty(first)?).is_empty());
    assert_eq!(script.next_wake_at(1), None);
    for millis in [10, 20, 30] {
        assert!(
            script
                .at(millis, wants(ViewState::Unchanged, None)?)
                .is_empty()
        );
        assert!(script.at(millis, display_ready()?).is_empty());
    }
    assert_eq!(script.wakes, []);
    let again = script.compose_at(40, wants(ViewState::Changed, None)?)?;
    assert_eq!(again.sequence, first.sequence + 1);
    Ok(())
}

#[test]
fn a_moving_scene_of_an_empty_surface_draws_nothing_until_the_view_changes() -> TestResult {
    let mut script = Script::opened(Redraw::OnChange)?;
    let first = script.drawn_at(0, wants(ViewState::Changed, None)?)?;
    assert!(script.at(1, empty(first)?).is_empty());
    assert!(script.at(1, published(Some(ms(5)))?).is_empty());
    assert!(script.at(2, built(first.sequence)?).is_empty());
    assert!(script.at(5, wants(ViewState::Unchanged, None)?).is_empty());
    assert!(script.at(6, wants(ViewState::Unchanged, None)?).is_empty());
    assert_eq!(script.next_wake_at(6), None);
    assert_eq!(script.wakes, []);
    let again = script.compose_at(7, wants(ViewState::Changed, None)?)?;
    assert_eq!(again.sequence, first.sequence + 1);
    Ok(())
}

#[test]
fn a_view_deadline_still_wakes_an_empty_surface_to_find_a_change_of_the_view() -> TestResult {
    let mut script = Script::opened(Redraw::OnChange)?;
    let first = script.drawn_at(0, wants(ViewState::Changed, None)?)?;
    assert!(script.at(1, empty(first)?).is_empty());
    assert!(
        script
            .at(2, wants(ViewState::Unchanged, Some(ms(8)))?)
            .is_empty()
    );
    assert_eq!(script.wakes, [Some(ms(8))]);
    let again = script.compose_at(8, wants(ViewState::Changed, None)?)?;
    assert_eq!(again.sequence, first.sequence + 1);
    Ok(())
}

#[test]
fn an_empty_surface_with_a_state_change_in_its_frame_starts_a_commit() -> TestResult {
    let mut script = Script::opened(Redraw::OnChange)?;
    let composed = script.compose_at(0, wants(ViewState::Changed, None)?)?;
    assert!(
        script
            .at(0, SchedulerInput::StateChanged(script.window))
            .is_empty()
    );
    let drawn = script.render_at(1, built(composed.sequence)?)?;
    assert!(starts_commit(&script.at(2, empty(drawn)?), window()?));
    Ok(())
}
