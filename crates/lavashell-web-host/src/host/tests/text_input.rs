// SPDX-License-Identifier: GPL-3.0-only
use super::*;

#[test]
fn a_text_session_drives_the_textarea_and_its_edits_reach_the_surface() -> TestResult {
    let mut hosting = Hosting::shown()?;
    let surface = hosting.surface;
    let shown = TextareaState {
        value: "ab".to_owned(),
        selection_start: 2,
        selection_end: 2,
        direction: SelectionDirection::Forward,
    };
    let opened = hosting.open_text_session()?;
    assert_eq!(
        opened[1..],
        [
            Seen::Browser(BrowserCommand::Textarea(
                TextareaCommand::SetValueAndSelection(shown.clone())
            )),
            Seen::Browser(BrowserCommand::Textarea(TextareaCommand::Focus)),
        ]
    );
    let typed = TextareaState {
        value: "abc".to_owned(),
        selection_start: 3,
        selection_end: 3,
        ..shown
    };
    let handling = hosting.host.textarea(TextareaEvent::Input(typed));
    assert_eq!(handling.default_action, DefaultAction::Run);
    assert_eq!(
        seen(handling.outputs),
        [Seen::Surface(
            surface,
            SurfaceEvent::Text(TextCommand::Commit("c".to_owned()))
        )]
    );
    assert_eq!(
        hosting.request(PlatformRequest::TextInput(TextInputRequest {
            surface,
            session: None
        }))?,
        [Seen::Browser(BrowserCommand::Textarea(
            TextareaCommand::Blur
        ))]
    );
    Ok(())
}

#[test]
fn a_text_session_for_a_surface_not_shown_is_not_opened() -> TestResult {
    let mut hosting = Hosting::laid_out()?;
    assert_eq!(hosting.open_text_session()?, []);
    Ok(())
}
