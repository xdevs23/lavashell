// SPDX-License-Identifier: GPL-3.0-only
use super::*;
use crate::tests::TestError;
use crate::text_input::CursorUpdates;
use lavashell_core::input_method::TextAction;
use lavashell_core::keyboard::Key;
use lavashell_core::prelude::{
    Density, Dp, DpExt, InputEvent, Modifier, Size, State, TextFieldOptions, TextMeasurer,
    TextStyle, View, Viewport,
};
use lavashell_core::view::frame_into;
use lavashell_test_fixtures::{RecordedScene, WithoutFailures};

struct Metrics;

impl TextMeasurer for Metrics {
    fn measure(&mut self, value: &str, style: &TextStyle<Dp>, width: Dp) -> Size {
        let natural: Dp = iter::repeat_n(style.size, value.chars().count()).sum();
        Size::new(natural.min(width), style.size)
    }
}

struct Field {
    view: View,
    value: State<String>,
    mirror: FieldMirror,
}

impl Field {
    fn typed(typed: &str) -> Result<Self, TestError> {
        let value = State::new(String::new());
        let edited = value.clone();
        let mut view = View::new(lavashell_test_fixtures::facts(), move |ui| {
            let edited = edited.clone();
            ui.text_input(
                edited.get(),
                TextFieldOptions::default(),
                Modifier::new().size(400.dp(), 40.dp()),
                move |text| edited.set(text),
            );
        });
        let viewport = Viewport::new(Size::new(420.dp(), 50.dp()), Density::ONE);
        let mut scene = RecordedScene::default();
        (frame_into(&mut view, viewport, &mut Metrics, &mut scene)).without_failures()?;
        view.input(InputEvent::Key {
            key: Key::Tab,
            shift: false,
        });
        view.input(InputEvent::Text(typed.to_owned()));
        let mut field = Self {
            view,
            value,
            mirror: FieldMirror::Opaque(OpaqueField::default()),
        };
        field.mirror = FieldMirror::of(&FieldText::Surrounding(field.surrounding()?));
        Ok(field)
    }

    fn selected(typed: &str, cursor: usize, anchor: usize) -> Result<Self, TestError> {
        let mut field = Self::typed(typed)?;
        field
            .view
            .apply_text(TextCommand::SetSelection { cursor, anchor });
        field.mirror = FieldMirror::of(&FieldText::Surrounding(field.surrounding()?));
        Ok(field)
    }

    fn surrounding(&self) -> Result<SurroundingText, TestError> {
        match self.view.text_session().map(|session| session.text) {
            Some(FieldText::Surrounding(surrounding)) => Ok(surrounding),
            _ => Err(TestError::NoSurroundingText),
        }
    }

    fn edit(&mut self, edit: ImeEdit) -> Result<Vec<TextCommand>, TestError> {
        let MirroredEdit { commands, shown } = self.mirror.apply(edit);
        let mut seen = Vec::new();
        for command in &commands {
            self.view.apply_text(command.clone());
            let surrounding = self.surrounding()?;
            seen.push(ExpectedText {
                text: surrounding.text().to_owned(),
                cursor: surrounding.cursor(),
                anchor: surrounding.anchor(),
            });
        }
        assert_eq!(
            seen, shown,
            "the field showed other states than the mirror expected"
        );
        let FieldMirror::Known(known) = &self.mirror else {
            return Ok(commands);
        };
        assert!(known.app_state().shows(&self.surrounding()?));
        Ok(commands)
    }

    fn edited(&self) -> Option<EditedText> {
        self.mirror.edited_text()
    }
}

fn commit(text: &str, new_cursor: i32) -> ImeEdit {
    ImeEdit::CommitText {
        text: text.to_owned(),
        new_cursor,
    }
}

fn compose(text: &str, new_cursor: i32) -> ImeEdit {
    ImeEdit::SetComposingText {
        text: text.to_owned(),
        new_cursor,
    }
}

fn shown_preedit(text: &str, cursor: Option<Range<usize>>) -> Result<TextCommand, TestError> {
    Ok(TextCommand::SetPreedit(Some(Preedit::new(
        text.to_owned(),
        cursor,
    )?)))
}

fn select(cursor: usize, anchor: usize) -> TextCommand {
    TextCommand::SetSelection { cursor, anchor }
}

fn edited_selection(field: &Field) -> Option<(Range<u32>, Option<Range<u32>>)> {
    field
        .edited()
        .map(|edited| (edited.selection(), edited.composing()))
}

#[test]
fn committed_text_replaces_the_selection_and_leaves_the_cursor_after_it() -> Result<(), TestError> {
    let mut field = Field::selected("a🙂b", 5, 1)?;
    let commands = field.edit(commit("x", 1))?;
    let committed = [
        TextCommand::Commit("x".to_owned()),
        TextCommand::SetPreedit(None),
    ];
    assert_eq!(commands, committed);
    assert_eq!(field.value.get(), "axb");
    assert_eq!(edited_selection(&field), Some((2..2, None)));
    Ok(())
}

#[test]
fn a_new_cursor_other_than_one_counts_code_units_from_the_committed_text() -> Result<(), TestError>
{
    let mut before = Field::typed("a🙂b")?;
    let commands = before.edit(commit("雪", 0))?;
    assert_eq!(commands.last(), Some(&select(6, 6)));
    assert_eq!(before.value.get(), "a🙂b雪");
    assert_eq!(edited_selection(&before), Some((4..4, None)));

    let mut into_a_pair = Field::typed("a🙂b")?;
    let commands = into_a_pair.edit(commit("x", -2))?;
    assert_eq!(commands.last(), Some(&select(1, 1)));

    let mut past = Field::selected("a🙂b", 1, 1)?;
    let commands = past.edit(commit("x", 2))?;
    assert_eq!(commands.last(), Some(&select(6, 6)));
    assert_eq!(past.value.get(), "ax🙂b");

    let mut beyond = Field::typed("ab")?;
    let commands = beyond.edit(commit("c", 40))?;
    assert_eq!(commands.len(), 2, "{commands:?}");
    Ok(())
}

#[test]
fn committed_text_replaces_the_composing_text() -> Result<(), TestError> {
    let mut field = Field::typed("a ")?;
    let composed = field.edit(compose("wor", 1))?;
    assert_eq!(composed, [shown_preedit("wor", Some(3..3))?]);
    assert_eq!(field.value.get(), "a ");
    let commands = field.edit(commit("word", 1))?;
    let committed = [
        TextCommand::Commit("word".to_owned()),
        TextCommand::SetPreedit(None),
    ];
    assert_eq!(commands, committed);
    assert_eq!(field.value.get(), "a word");
    assert_eq!(edited_selection(&field), Some((6..6, None)));
    Ok(())
}

#[test]
fn composing_text_becomes_the_preedit_and_stays_out_of_the_value() -> Result<(), TestError> {
    let mut field = Field::typed("ab")?;
    assert_eq!(
        field.edit(compose("c", 1))?,
        [shown_preedit("c", Some(1..1))?]
    );
    assert_eq!(edited_selection(&field), Some((3..3, Some(2..3))));
    assert_eq!(
        field.edit(compose("cd", 0))?,
        [shown_preedit("cd", Some(0..0))?]
    );
    assert_eq!(edited_selection(&field), Some((2..2, Some(2..4))));
    assert_eq!(field.value.get(), "ab");
    assert_eq!(field.edit(compose("", 1))?, [TextCommand::SetPreedit(None)]);
    assert_eq!(field.value.get(), "ab");
    assert_eq!(edited_selection(&field), Some((2..2, None)));
    Ok(())
}

#[test]
fn composing_over_a_selection_replaces_it_and_empty_composing_text_deletes_it()
-> Result<(), TestError> {
    let mut replaced = Field::selected("abcd", 3, 1)?;
    assert_eq!(
        replaced.edit(compose("x", 1))?,
        [shown_preedit("x", Some(1..1))?]
    );
    assert_eq!(replaced.value.get(), "ad");

    let mut deleted = Field::selected("abcd", 3, 1)?;
    assert_eq!(
        deleted.edit(compose("", 1))?,
        [TextCommand::Commit(String::new())]
    );
    assert_eq!(deleted.value.get(), "ad");
    assert_eq!(edited_selection(&deleted), Some((1..1, None)));
    Ok(())
}

#[test]
fn a_composing_region_makes_existing_text_the_preedit() -> Result<(), TestError> {
    let mut field = Field::typed("hello world")?;
    let marked = field.edit(ImeEdit::SetComposingRegion(6..11))?;
    assert_eq!(marked, [select(11, 6), shown_preedit("world", Some(5..5))?]);
    assert_eq!(field.value.get(), "hello ");
    assert_eq!(edited_selection(&field), Some((11..11, Some(6..11))));

    let moved = field.edit(ImeEdit::SetComposingRegion(Range { start: 5, end: 0 }))?;
    let remarked = [
        TextCommand::Commit("world".to_owned()),
        TextCommand::SetPreedit(None),
        select(5, 0),
        shown_preedit("hello", None)?,
    ];
    assert_eq!(moved, remarked);
    assert_eq!(field.value.get(), " world");
    assert_eq!(field.edit(ImeEdit::SetComposingRegion(0..5))?, []);

    let unmarked = field.edit(ImeEdit::SetComposingRegion(3..3))?;
    let finished = [
        TextCommand::Commit("hello".to_owned()),
        TextCommand::SetPreedit(None),
        select(11, 11),
    ];
    assert_eq!(unmarked, finished);
    assert_eq!(field.value.get(), "hello world");
    Ok(())
}

#[test]
fn a_composing_region_inside_a_surrogate_pair_or_past_the_text_snaps_to_code_points()
-> Result<(), TestError> {
    let mut field = Field::typed("🙂🙂")?;
    let marked = field.edit(ImeEdit::SetComposingRegion(Range { start: 3, end: 1 }))?;
    assert_eq!(marked, [select(4, 0), shown_preedit("🙂", None)?]);
    let mut past = Field::typed("ab")?;
    let marked = past.edit(ImeEdit::SetComposingRegion(1..99))?;
    assert_eq!(marked, [select(2, 1), shown_preedit("b", Some(1..1))?]);
    Ok(())
}

#[test]
fn finishing_the_composition_commits_the_preedit_and_keeps_the_cursor() -> Result<(), TestError> {
    let mut field = Field::typed("x")?;
    assert_eq!(
        field.edit(compose("ab", 0))?,
        [shown_preedit("ab", Some(0..0))?]
    );
    let finished = [
        TextCommand::Commit("ab".to_owned()),
        TextCommand::SetPreedit(None),
        select(1, 1),
    ];
    assert_eq!(field.edit(ImeEdit::FinishComposingText)?, finished);
    assert_eq!(field.value.get(), "xab");
    assert_eq!(field.edit(ImeEdit::FinishComposingText)?, []);
    Ok(())
}

#[test]
fn deleting_surrounding_code_units_removes_whole_code_points() -> Result<(), TestError> {
    let mut field = Field::selected("a🙂b🙂c", 6, 6)?;
    let deleted = field.edit(ImeEdit::DeleteSurrounding {
        before: 3,
        after: 2,
    })?;
    let surrounding = TextCommand::DeleteSurrounding {
        before: 5,
        after: 4,
    };
    assert_eq!(deleted, [surrounding]);
    assert_eq!(field.value.get(), "ac");

    let mut half_a_pair = Field::typed("a🙂")?;
    let deleted = half_a_pair.edit(ImeEdit::DeleteSurrounding {
        before: 1,
        after: 0,
    })?;
    let whole = TextCommand::DeleteSurrounding {
        before: 4,
        after: 0,
    };
    assert_eq!(deleted, [whole]);
    assert_eq!(half_a_pair.value.get(), "a");

    let mut beyond = Field::selected("abc", 1, 1)?;
    let deleted = beyond.edit(ImeEdit::DeleteSurrounding {
        before: 40,
        after: 40,
    })?;
    let everything = TextCommand::DeleteSurrounding {
        before: 1,
        after: 2,
    };
    assert_eq!(deleted, [everything]);
    assert_eq!(beyond.value.get(), "");
    assert_eq!(
        beyond.edit(ImeEdit::DeleteSurrounding {
            before: 1,
            after: 1
        })?,
        []
    );
    Ok(())
}

#[test]
fn deleting_surrounding_code_points_counts_a_surrogate_pair_once() -> Result<(), TestError> {
    let mut field = Field::selected("a🙂b雪c", 6, 6)?;
    let deleted = field.edit(ImeEdit::DeleteSurroundingInCodePoints {
        before: 2,
        after: 1,
    })?;
    let surrounding = TextCommand::DeleteSurrounding {
        before: 5,
        after: 3,
    };
    assert_eq!(deleted, [surrounding]);
    assert_eq!(field.value.get(), "ac");
    Ok(())
}

#[test]
fn deleting_around_a_composing_region_keeps_the_region_composing() -> Result<(), TestError> {
    let mut field = Field::typed("ab")?;
    assert_eq!(
        field.edit(compose("cd", 1))?,
        [shown_preedit("cd", Some(2..2))?]
    );
    let deleted = field.edit(ImeEdit::DeleteSurrounding {
        before: 1,
        after: 0,
    })?;
    let kept = [
        TextCommand::Commit("cd".to_owned()),
        TextCommand::SetPreedit(None),
        select(4, 2),
        TextCommand::DeleteSurrounding {
            before: 1,
            after: 0,
        },
        select(3, 1),
        shown_preedit("cd", Some(2..2))?,
    ];
    assert_eq!(deleted, kept);
    assert_eq!(field.value.get(), "a");
    assert_eq!(edited_selection(&field), Some((3..3, Some(1..3))));
    Ok(())
}

#[test]
fn a_selection_by_the_input_method_moves_on_code_points_and_ignores_offsets_past_the_text()
-> Result<(), TestError> {
    let mut field = Field::typed("a🙂b")?;
    assert_eq!(field.edit(ImeEdit::SetSelection(1..3))?, [select(5, 1)]);
    assert_eq!(edited_selection(&field), Some((1..3, None)));
    assert_eq!(field.edit(ImeEdit::SetSelection(2..2))?, [select(1, 1)]);
    assert_eq!(field.edit(ImeEdit::SetSelection(0..5))?, []);
    assert_eq!(field.edit(ImeEdit::SetSelection(1..1))?, []);
    assert_eq!(edited_selection(&field), Some((1..1, None)));
    Ok(())
}

#[test]
fn a_selection_while_composing_moves_only_the_cursor_of_the_preedit() -> Result<(), TestError> {
    let mut field = Field::typed("x")?;
    assert_eq!(
        field.edit(compose("abc", 1))?,
        [shown_preedit("abc", Some(3..3))?]
    );
    assert_eq!(
        field.edit(ImeEdit::SetSelection(2..2))?,
        [shown_preedit("abc", Some(1..1))?]
    );
    assert_eq!(
        field.edit(ImeEdit::SetSelection(0..0))?,
        [shown_preedit("abc", None)?]
    );
    assert_eq!(
        field.edit(ImeEdit::SetSelection(4..4))?,
        [shown_preedit("abc", Some(3..3))?]
    );
    assert_eq!(edited_selection(&field), Some((4..4, Some(1..4))));
    Ok(())
}

#[test]
fn an_editor_action_becomes_an_action_command_and_edits_that_change_nothing_send_nothing()
-> Result<(), TestError> {
    let mut field = Field::typed("ab")?;
    let MirroredEdit { commands, shown } = field
        .mirror
        .apply(ImeEdit::PerformEditorAction(TextAction::Done));
    assert_eq!(commands, [TextCommand::Action(TextAction::Done)]);
    assert_eq!(shown, []);
    for unchanged in [
        ImeEdit::BeginBatchEdit,
        ImeEdit::EndBatchEdit,
        ImeEdit::RequestCursorUpdates(CursorUpdates::default()),
    ] {
        assert_eq!(field.edit(unchanged)?, []);
    }
    Ok(())
}

#[test]
fn a_field_with_hidden_text_sends_deletions_as_keys_and_ignores_selections() -> Result<(), TestError>
{
    let mut hidden = FieldMirror::of(&FieldText::Protected);
    let committed = hidden.apply(commit("pw", 1)).commands;
    let commit_commands = [
        TextCommand::Commit("pw".to_owned()),
        TextCommand::SetPreedit(None),
    ];
    assert_eq!(committed, commit_commands);
    assert_eq!(
        hidden.apply(compose("ab", 1)).commands,
        [shown_preedit("ab", Some(2..2))?]
    );
    assert_eq!(
        hidden.apply(compose("abc", -4)).commands,
        [shown_preedit("abc", Some(0..0))?]
    );
    let finished = [
        TextCommand::Commit("abc".to_owned()),
        TextCommand::SetPreedit(None),
    ];
    assert_eq!(
        hidden.apply(ImeEdit::FinishComposingText).commands,
        finished
    );
    let deleted = hidden.apply(ImeEdit::DeleteSurrounding {
        before: 2,
        after: 1,
    });
    assert_eq!(
        deleted.commands,
        [TextCommand::DeleteBackward, TextCommand::DeleteBackward]
    );
    assert_eq!(deleted.shown, []);
    assert_eq!(hidden.apply(ImeEdit::SetSelection(0..0)).commands, []);
    assert_eq!(hidden.edited_text(), None);
    assert_eq!(hidden.reported_selection(), None);
    assert!(!hidden.is_composing());
    Ok(())
}

#[test]
fn a_field_with_hidden_text_deletes_at_most_the_text_the_input_method_entered() {
    let mut hidden = FieldMirror::of(&FieldText::Unknown);
    let entered = hidden.apply(commit("a🙂b", 1)).commands;
    assert_eq!(entered.len(), 2);
    let pair_and_letter = hidden.apply(ImeEdit::DeleteSurrounding {
        before: 2,
        after: 0,
    });
    assert_eq!(
        pair_and_letter.commands,
        [TextCommand::DeleteBackward, TextCommand::DeleteBackward]
    );
    let everything = hidden.apply(ImeEdit::DeleteSurroundingInCodePoints {
        before: u32::MAX,
        after: u32::MAX,
    });
    assert_eq!(everything.commands, [TextCommand::DeleteBackward]);
    let nothing_left = hidden.apply(ImeEdit::DeleteSurrounding {
        before: u32::MAX,
        after: 0,
    });
    assert_eq!(nothing_left.commands, []);
}

#[test]
fn the_mirror_distinguishes_echoes_selection_moves_and_changed_text() -> Result<(), TestError> {
    let mut field = Field::typed("abc")?;
    let shown = FieldText::Surrounding(field.surrounding()?);
    assert_eq!(field.mirror.see(&shown), SeenText::Same);
    let moved = FieldText::Surrounding(SurroundingText::new("abc".into(), 1, 0)?);
    assert_eq!(field.mirror.see(&moved), SeenText::SelectionMoved);
    assert_eq!(edited_selection(&field), Some((0..1, None)));
    let changed = FieldText::Surrounding(SurroundingText::at_end("abd"));
    assert_eq!(field.mirror.see(&changed), SeenText::Changed);
    assert_eq!(field.mirror.see(&FieldText::Protected), SeenText::Changed);
    Ok(())
}

#[test]
fn the_initial_text_carries_the_selection_in_code_units() -> Result<(), TestError> {
    let mut field = Field::typed("a🙂b")?;
    let selected = field.edit(ImeEdit::SetSelection(Range { start: 4, end: 1 }))?;
    assert_eq!(selected.len(), 1);
    let initial = InitialText {
        text: "a🙂b".to_owned(),
        utf16_selection: Range { start: 4, end: 1 },
    };
    assert_eq!(field.mirror.initial_text(), Some(initial));
    assert_eq!(FieldMirror::of(&FieldText::Protected).initial_text(), None);
    Ok(())
}
