// SPDX-License-Identifier: GPL-3.0-only
use super::shielded::{SPACE, Shield, Shielded, ShieldedField};
use super::*;
use crate::input_method::{Preedit, TextCommand};

const SHIELDS_FROM_TEXT: [Shield; 2] = [Shield::Stopped, Shield::Blocking(InputKind::Text)];

fn paints_text_containing(scene: &Scene, part: &str) -> bool {
    (scene.commands().into_iter()).any(|command| match command {
        DrawCommand::Text { text, .. } => text.contains(part),
        _ => false,
    })
}

fn composing(text: &str) -> Result<TextCommand, TestError> {
    Ok(TextCommand::SetPreedit(Some(Preedit::new(
        text.to_owned(),
        None,
    )?)))
}

const DELETE_ONE_BEFORE: TextCommand = TextCommand::DeleteSurrounding {
    before: 1,
    after: 0,
};

#[test]
fn a_field_shielded_from_text_after_taking_focus_holds_no_session_and_takes_no_edit() -> TestResult
{
    let mut field = ShieldedField::focused_with("ab")?;
    assert!(field.shielded.view.text_session().is_some());
    for shield in SHIELDS_FROM_TEXT {
        field.shielded.shield(shield)?;
        assert!(field.focus()?.focused, "{shield:?}");
        assert_eq!(field.shielded.view.text_session(), None, "{shield:?}");
        assert_eq!(field.shielded.view.editing_target(), None, "{shield:?}");
        field.shielded.view.apply_text(composing("zz")?);
        field.shielded.view.apply_text(DELETE_ONE_BEFORE);
        field
            .shielded
            .view
            .apply_text(TextCommand::Commit("q".to_owned()));
        assert_eq!(
            field
                .shielded
                .input([InputEvent::Text("c".to_owned()), SPACE])?,
            [
                Heard::Text("container", "c".to_owned()),
                Heard::Key("container", Shortcut::key(Key::Character('c'))),
                Heard::Text("container", " ".to_owned()),
                Heard::Key("container", Shortcut::key(Key::Space)),
            ],
            "{shield:?}"
        );
        assert!(
            !paints_text_containing(&field.shielded.scene, "zz"),
            "{shield:?}"
        );
        assert_eq!(field.value.get(), "ab", "{shield:?}");
        field.shielded.shield(Shield::Open)?;
        assert!(field.shielded.view.text_session().is_some(), "{shield:?}");
    }
    field.shielded.view.apply_text(composing("zz")?);
    field.shielded.frame()?;
    assert!(paints_text_containing(&field.shielded.scene, "zz"));
    field
        .shielded
        .view
        .apply_text(TextCommand::SetPreedit(None));
    field.shielded.view.apply_text(DELETE_ONE_BEFORE);
    field.shielded.frame()?;
    assert_eq!(field.value.get(), "a");
    Ok(())
}

#[test]
fn a_text_handler_shielded_from_text_after_taking_focus_holds_no_session() -> TestResult {
    let mut shielded = Shielded::composed(|ui, heard| {
        ui.spacer(100.dp(), 40.dp(), listening("child", heard));
    })?;
    for _ in 0..2 {
        shielded.view.input(TAB);
    }
    shielded.frame()?;
    assert!(shielded.view.tagged_state(&"child")?.focus.focused);
    assert!(shielded.view.text_session().is_some());
    let commit = || TextCommand::Commit("x".to_owned());
    for shield in SHIELDS_FROM_TEXT {
        shielded.shield(shield)?;
        assert!(
            shielded.view.tagged_state(&"child")?.focus.focused,
            "{shield:?}"
        );
        assert_eq!(shielded.view.text_session(), None, "{shield:?}");
        shielded.view.apply_text(commit());
        assert_eq!(shielded.heard.get(), [], "{shield:?}");
        shielded.shield(Shield::Open)?;
        assert!(shielded.view.text_session().is_some(), "{shield:?}");
    }
    shielded.view.apply_text(commit());
    assert_eq!(
        shielded.heard.get(),
        [x_typed_at("child"), x_typed_at("container")].concat()
    );
    Ok(())
}
