// SPDX-License-Identifier: GPL-3.0-only
use super::focus_screen::FocusScreen;
use super::*;

#[test]
fn closing_a_sheet_returns_focus_to_the_node_focused_before_it_opened() -> TestResult {
    let mut screen = FocusScreen::shown()?;
    screen.press("terminal")?;
    screen.panels.sheet.set(true);
    screen.frame()?;
    assert_eq!(screen.focused(), Some(tagged("sheet button")));
    screen.panels.sheet.set(false);
    screen.frame()?;
    assert_eq!(screen.focused(), Some(tagged("terminal")));
    assert_eq!(
        screen.view.accessibility().focus,
        Some(screen.id_of("terminal")?)
    );
    Ok(())
}

#[test]
fn closing_nested_modals_returns_focus_through_each_of_them() -> TestResult {
    let mut screen = FocusScreen::shown()?;
    screen.press("terminal")?;
    screen.panels.sheet.set(true);
    screen.frame()?;
    screen.request().focus("close sheet");
    screen.frame()?;
    screen.panels.confirmation.set(true);
    screen.frame()?;
    assert_eq!(screen.focused(), Some(tagged("confirm")));
    screen.panels.confirmation.set(false);
    screen.frame()?;
    assert_eq!(screen.focused(), Some(tagged("close sheet")));
    screen.panels.sheet.set(false);
    screen.frame()?;
    assert_eq!(screen.focused(), Some(tagged("terminal")));
    Ok(())
}

#[test]
fn closing_both_nested_modals_at_once_returns_focus_to_the_node_before_both() -> TestResult {
    let mut screen = FocusScreen::shown()?;
    screen.press("terminal")?;
    screen.panels.sheet.set(true);
    screen.frame()?;
    screen.panels.confirmation.set(true);
    screen.frame()?;
    screen.panels.confirmation.set(false);
    screen.panels.sheet.set(false);
    screen.frame()?;
    assert_eq!(screen.focused(), Some(tagged("terminal")));
    Ok(())
}

#[test]
fn a_node_removed_or_disabled_under_a_sheet_does_not_get_focus_back() -> TestResult {
    let losses: [fn(&FocusScreen); 2] = [
        |screen| screen.panels.terminal_shown.set(false),
        |screen| screen.panels.terminal_enabled.set(false),
    ];
    for lose_terminal in losses {
        let mut screen = FocusScreen::shown()?;
        screen.press("terminal")?;
        screen.panels.sheet.set(true);
        screen.frame()?;
        lose_terminal(&screen);
        screen.frame()?;
        screen.panels.sheet.set(false);
        screen.frame()?;
        assert_eq!(screen.view.focus(), None);
    }
    Ok(())
}

#[test]
fn a_node_lost_under_a_closed_modal_returns_focus_into_the_modal_below() -> TestResult {
    let losses: [fn(&FocusScreen); 2] = [
        |screen| screen.panels.close_sheet_shown.set(false),
        |screen| screen.panels.close_sheet_enabled.set(false),
    ];
    for lose_close_sheet in losses {
        let mut screen = FocusScreen::shown()?;
        screen.panels.sheet.set(true);
        screen.frame()?;
        screen.request().focus("close sheet");
        screen.frame()?;
        assert_eq!(screen.focused(), Some(tagged("close sheet")));
        screen.panels.confirmation.set(true);
        screen.frame()?;
        assert_eq!(screen.focused(), Some(tagged("confirm")));
        lose_close_sheet(&screen);
        screen.frame()?;
        screen.panels.confirmation.set(false);
        screen.frame()?;
        assert_eq!(screen.focused(), Some(tagged("sheet button")));
    }
    Ok(())
}
