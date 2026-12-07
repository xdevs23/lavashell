// SPDX-License-Identifier: GPL-3.0-only
use super::shielded::{SPACE, Shield, ShieldedField};
use super::*;

const SPACE_KEY: Shortcut = Shortcut::key(Key::Space);

fn blocking_keys(_: &State<Vec<Heard>>) -> InputPropagation {
    blocking(InputKind::Key)
}

fn blocking_text(_: &State<Vec<Heard>>) -> InputPropagation {
    blocking(InputKind::Text)
}

fn space_typed_at(node: &'static str) -> [Heard; 2] {
    [
        Heard::Text(node, " ".to_owned()),
        Heard::Key(node, SPACE_KEY),
    ]
}

#[test]
fn a_default_pass_types_a_space_key_as_text_and_activates_the_child() -> TestResult {
    let mut nested = Nested::composed(Some(passing), Some(passing))?;
    nested.focus_child_by_keyboard()?;
    assert_eq!(
        nested.input([SPACE, InputEvent::KeyRelease(Key::Space)]),
        [
            Heard::Text("child", " ".to_owned()),
            Heard::Key("child", SPACE_KEY),
            Heard::Activated("child"),
        ]
    );
    Ok(())
}

#[test]
fn blocking_keys_keeps_typed_text_in_its_key_form_and_the_space_key_from_the_child() -> TestResult {
    let mut nested = Nested::composed(None, Some(blocking_keys))?;
    nested.focus_child_by_keyboard()?;
    assert_eq!(
        nested.input([InputEvent::Text("x".to_owned())]),
        [
            vec![Heard::Text("child", "x".to_owned())],
            x_typed_at("container").to_vec(),
            x_typed_at("root").to_vec(),
        ]
        .concat()
    );
    assert_eq!(
        nested.input([SPACE, InputEvent::KeyRelease(Key::Space)]),
        [space_typed_at("container"), space_typed_at("root")].concat()
    );
    Ok(())
}

#[test]
fn blocking_text_keeps_typed_text_and_the_text_form_of_the_space_key_from_the_child() -> TestResult
{
    let mut nested = Nested::composed(None, Some(blocking_text))?;
    nested.focus_child_by_keyboard()?;
    assert_eq!(
        nested.input([InputEvent::Text("x".to_owned())]),
        [x_typed_at("container"), x_typed_at("root")].concat()
    );
    assert_eq!(
        nested.input([SPACE, InputEvent::KeyRelease(Key::Space)]),
        [Heard::Key("child", SPACE_KEY), Heard::Activated("child")]
    );
    Ok(())
}

#[test]
fn a_space_key_types_no_space_into_a_field_shielded_from_text_while_editing_keys_still_reach_it()
-> TestResult {
    let mut field = ShieldedField::focused_with("ab")?;
    field.shielded.shield(Shield::Blocking(InputKind::Text))?;
    assert_eq!(field.shielded.input([SPACE])?, space_typed_at("container"));
    assert_eq!(field.value.get(), "ab");
    let backspace = InputEvent::Key {
        key: Key::Backspace,
        shift: false,
    };
    assert_eq!(field.shielded.input([backspace])?, []);
    assert_eq!(field.value.get(), "a");
    field.shielded.shield(Shield::Blocking(InputKind::Key))?;
    assert_eq!(
        field.shielded.input([InputEvent::Text("c".to_owned())])?,
        []
    );
    assert_eq!(field.value.get(), "ac");
    assert_eq!(field.shielded.input([SPACE])?, space_typed_at("container"));
    assert_eq!(field.value.get(), "ac");
    Ok(())
}
