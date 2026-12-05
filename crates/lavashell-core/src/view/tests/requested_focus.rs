// SPDX-License-Identifier: GPL-3.0-only
use super::focus_screen::FocusScreen;
use super::*;

#[test]
fn a_callback_focuses_a_shown_node_as_soon_as_its_input_is_handled() -> TestResult {
    let mut screen = FocusScreen::shown()?;
    screen.press("focus terminal")?;
    assert_eq!(screen.focused(), Some(tagged("terminal")));
    Ok(())
}

#[test]
fn a_request_between_frames_focuses_its_node_in_the_next_frame() -> TestResult {
    let mut screen = FocusScreen::shown()?;
    screen.request().focus("open sheet");
    assert!(screen.view.needs_visual_frame());
    screen.frame()?;
    assert_eq!(screen.focused(), Some(tagged("open sheet")));
    assert_eq!(
        screen.view.accessibility().focus,
        Some(screen.id_of("open sheet")?)
    );
    Ok(())
}

#[test]
fn a_callback_that_reveals_a_field_focuses_it_once_it_is_composed() -> TestResult {
    let mut screen = FocusScreen::shown()?;
    screen.press("open search")?;
    assert_eq!(screen.focused(), Some(tagged("open search")));
    assert_eq!(screen.view.text_session(), None);
    screen.frame()?;
    assert_eq!(screen.focused(), Some(tagged("search field")));
    assert!(screen.view.text_session().is_some());
    assert_eq!(
        screen.view.accessibility().focus,
        Some(screen.id_of("search field")?)
    );
    Ok(())
}

#[test]
fn a_callback_that_closes_a_sheet_focuses_its_target_over_the_returned_focus() -> TestResult {
    let mut screen = FocusScreen::shown()?;
    screen.press("open sheet")?;
    screen.frame()?;
    screen.panels.focused_on_close.set(Some("terminal"));
    screen.press("close sheet")?;
    screen.frame()?;
    assert_eq!(screen.focused(), Some(tagged("terminal")));
    Ok(())
}

#[test]
fn clearing_focus_while_a_sheet_closes_wins_over_the_returned_focus() -> TestResult {
    let mut screen = FocusScreen::shown()?;
    screen.press("terminal")?;
    screen.panels.sheet.set(true);
    screen.frame()?;
    assert_eq!(screen.focused(), Some(tagged("sheet button")));
    screen.panels.sheet.set(false);
    screen.request().clear_focus();
    screen.frame()?;
    assert_eq!(screen.view.focus(), None);
    assert_eq!(screen.view.accessibility().focus, None);
    Ok(())
}

#[test]
fn moving_focus_out_of_a_field_ends_its_text_session() -> TestResult {
    let mut screen = FocusScreen::shown()?;
    screen.press("open search")?;
    screen.frame()?;
    screen.request().focus("terminal");
    screen.frame()?;
    assert_eq!(screen.focused(), Some(tagged("terminal")));
    assert_eq!(screen.view.text_session(), None);
    Ok(())
}

#[test]
fn clearing_focus_leaves_no_node_focused() -> TestResult {
    let mut screen = FocusScreen::shown()?;
    screen.press("open search")?;
    screen.frame()?;
    screen.request().clear_focus();
    screen.frame()?;
    assert_eq!(screen.view.focus(), None);
    assert_eq!(screen.view.text_session(), None);
    assert_eq!(screen.view.accessibility().focus, None);
    Ok(())
}

#[test]
fn a_request_for_a_node_that_cannot_take_focus_keeps_the_focus() -> TestResult {
    for target in ["absent", "plain", "disabled", "in disabled"] {
        let mut screen = FocusScreen::shown()?;
        screen.press("terminal")?;
        screen.request().focus(target);
        screen.frame()?;
        assert_eq!(screen.focused(), Some(tagged("terminal")), "{target}");
        assert!(!screen.view.focus_requests().is_pending(), "{target}");
    }
    Ok(())
}

#[test]
fn a_request_for_a_shared_tag_focuses_the_first_of_its_nodes_that_takes_focus() -> TestResult {
    let mut screen = FocusScreen::shown()?;
    let twins = screen.ids_of("twin");
    assert_eq!(twins.len(), 2);
    screen.request().focus("twin");
    screen.frame()?;
    assert_eq!(screen.view.focus(), twins.get(1).copied());
    Ok(())
}

#[test]
fn a_request_made_while_composing_focuses_its_node_and_settles() -> TestResult {
    let mut screen = FocusScreen::shown()?;
    screen.panels.focused_while_composing.set(Some("terminal"));
    screen.frame()?;
    assert_eq!(screen.focused(), Some(tagged("terminal")));
    screen.frame()?;
    assert_eq!(screen.focused(), Some(tagged("terminal")));
    assert!(!screen.view.needs_visual_frame());
    Ok(())
}

#[test]
fn a_request_for_a_node_behind_an_open_sheet_keeps_the_focus_in_the_sheet() -> TestResult {
    let mut screen = FocusScreen::shown()?;
    screen.panels.sheet.set(true);
    screen.frame()?;
    assert_eq!(screen.focused(), Some(tagged("sheet button")));
    screen.request().focus("terminal");
    screen.frame()?;
    assert_eq!(screen.focused(), Some(tagged("sheet button")));
    Ok(())
}

#[test]
fn a_requested_focus_shows_only_after_keyboard_input() -> TestResult {
    let mut screen = FocusScreen::shown()?;
    screen.press("focus terminal")?;
    assert!(!screen.view.tagged_state(&"terminal")?.focus.visible);
    screen.view.input(TAB);
    screen.request().focus("terminal");
    screen.frame()?;
    assert!(screen.view.tagged_state(&"terminal")?.focus.visible);
    Ok(())
}
