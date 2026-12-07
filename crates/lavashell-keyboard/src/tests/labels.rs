// SPDX-License-Identifier: GPL-3.0-only
use super::painted::{painted, previews};
use super::popups::{bounds, host_at, long_press};
use super::*;
use crate::look::FACE_MARGIN;

const KEY_WORD: Output = Output {
    label: "ZWNJ",
    text: "\u{200C}",
};

const MORE_WORD: Output = Output {
    label: "NBSP",
    text: "\u{A0}",
};

const MIRRORED: Output = Output {
    label: "(",
    text: ")",
};

const WIDE_WORD: Output = Output {
    label: "LINEFEED",
    text: "\n",
};

const NARROW: Percent = Percent::from_percent(6);

const WIDE: Percent = Percent::from_percent(15);

fn with_key_for_m(key: Typed, span: Percent) -> &'static Layout {
    let layout = static_layout("xx-word", ["qwertyuiop", "asdfghjklm", "zxcvbn"], &[], &[]);
    let rows: Rows = (layout.letters.off.iter())
        .map(|row| -> &'static [Slot] {
            (row.iter())
                .map(|slot| match slot.key {
                    Some(Cap::Typed(typed)) if typed.output.label == "m" => Slot {
                        key: Some(Cap::Typed(key)),
                        span,
                    },
                    _ => *slot,
                })
                .collect::<Vec<_>>()
                .leak()
        })
        .collect::<Vec<_>>()
        .leak();
    Box::leak(Box::new(Layout {
        letters: Letters {
            off: rows,
            automatic: rows,
            manual: rows,
            locked: rows,
        },
        ..*layout
    }))
}

fn with_narrow_word_key() -> &'static Layout {
    let more: &'static [Output] = &[MORE_WORD];
    let key = Typed {
        more,
        variants: more,
        ..Typed::of(KEY_WORD)
    };
    with_key_for_m(key, NARROW)
}

fn painted_inside(host: &Host, label: &str, room: Rect) -> Vec<Rect> {
    let painted_labels = painted(&host.scene, &|command| match command {
        DrawCommand::Text { text, rect, .. } if text == label => Some(*rect),
        _ => None,
    });
    (painted_labels.into_iter())
        .filter(|rect| room.contains(rect.center()))
        .collect()
}

fn only_label(host: &Host, label: &str, room: Rect) -> Rect {
    let inside = painted_inside(host, label, room);
    assert_eq!(inside.len(), 1, "{label} once in {room:?}: {inside:?}");
    inside[0]
}

fn clearly_smaller(length: Dp, than: Dp) -> bool {
    length < than && !near_length(length, than)
}

fn assert_smaller_than_a_letter_within(host: &Host, label: &str, room: Rect, letter: Rect) {
    let label = only_label(host, label, room);
    assert!(
        label.x >= room.x && label.x + label.width <= room.x + room.width,
        "{label:?} within {room:?}"
    );
    assert!(
        clearly_smaller(label.height, letter.height),
        "{label:?} on one line smaller than {letter:?}"
    );
}

fn assert_within_preview_room(host: &Host, label: &str, bubble: Rect) -> Rect {
    let label = only_label(host, label, bubble);
    let (start, end) = (
        bubble.x + FACE_MARGIN,
        bubble.x + bubble.width - FACE_MARGIN,
    );
    assert!(
        label.x >= start && label.x + label.width <= end,
        "{label:?} within {bubble:?} inset by {FACE_MARGIN:?}"
    );
    label
}

fn held_with_preview(host: &mut Host, label: &str) -> Result<Rect, TestError> {
    let key = bounds(host, &Role::Button, label)?;
    host.view
        .input(InputEvent::TouchDown(finger(1, key.center())));
    host.frame()?;
    host.at(host.time + LONG_PRESS / 2)?;
    let bubble = previews(&host.scene);
    assert_eq!(bubble.len(), 1, "{label}");
    Ok(Rect::new(
        bubble[0].x,
        bubble[0].y,
        bubble[0].width,
        key.y - bubble[0].y,
    ))
}

#[test]
fn a_label_too_wide_for_its_key_at_letter_size_shows_smaller_on_one_line_and_types_its_text()
-> Result<(), TestError> {
    let mut host = host_at(Placement::FullWidth, vec![with_narrow_word_key()])?;
    let letter_key = bounds(&host, &Role::Button, "q")?;
    let letter = only_label(&host, "q", letter_key);
    let key = bounds(&host, &Role::Button, KEY_WORD.label)?;
    assert_smaller_than_a_letter_within(&host, KEY_WORD.label, key, letter);
    tap(&mut host.view, KEY_WORD.label)?;
    host.frame()?;
    assert_eq!(host.sent(), [Host::commit(KEY_WORD.text)]);
    Ok(())
}

#[test]
fn a_label_that_fits_its_key_at_letter_size_shows_at_least_as_large_in_its_preview()
-> Result<(), TestError> {
    let layouts = vec![with_key_for_m(Typed::of(WIDE_WORD), WIDE)];
    let mut letter_host = host_at(Placement::FullWidth, layouts.clone())?;
    let letter_key = bounds(&letter_host, &Role::Button, "q")?;
    let letter = only_label(&letter_host, "q", letter_key);
    let letter_bubble = held_with_preview(&mut letter_host, "q")?;
    let letter_preview = only_label(&letter_host, "q", letter_bubble);
    let mut host = host_at(Placement::FullWidth, layouts)?;
    let key = bounds(&host, &Role::Button, WIDE_WORD.label)?;
    let on_key = only_label(&host, WIDE_WORD.label, key);
    assert!(
        near_length(on_key.height, letter.height),
        "{on_key:?} {letter:?}"
    );
    let bubble = held_with_preview(&mut host, WIDE_WORD.label)?;
    let previewed = assert_within_preview_room(&host, WIDE_WORD.label, bubble);
    assert!(
        clearly_smaller(previewed.height, letter_preview.height),
        "{previewed:?} smaller than {letter_preview:?}"
    );
    assert!(
        !clearly_smaller(previewed.height, on_key.height),
        "{previewed:?} at least as large as {on_key:?}"
    );
    Ok(())
}

#[test]
fn a_label_shrunk_on_its_key_shows_larger_in_its_preview_and_clear_of_its_edges()
-> Result<(), TestError> {
    let layouts = vec![with_narrow_word_key()];
    let mut letter_host = host_at(Placement::FullWidth, layouts.clone())?;
    let letter_key = bounds(&letter_host, &Role::Button, "q")?;
    let letter = only_label(&letter_host, "q", letter_key);
    let letter_bubble = held_with_preview(&mut letter_host, "q")?;
    let letter_preview = only_label(&letter_host, "q", letter_bubble);
    let mut host = host_at(Placement::FullWidth, layouts)?;
    let key = bounds(&host, &Role::Button, KEY_WORD.label)?;
    assert_smaller_than_a_letter_within(&host, KEY_WORD.label, key, letter);
    let on_key = only_label(&host, KEY_WORD.label, key);
    let bubble = held_with_preview(&mut host, KEY_WORD.label)?;
    let previewed = assert_within_preview_room(&host, KEY_WORD.label, bubble);
    assert!(
        clearly_smaller(previewed.height, letter_preview.height),
        "{previewed:?} smaller than {letter_preview:?}"
    );
    assert!(
        clearly_smaller(on_key.height, previewed.height),
        "{previewed:?} larger than {on_key:?}"
    );
    Ok(())
}

#[test]
fn a_label_too_wide_for_its_more_key_entry_shows_smaller_on_one_line() -> Result<(), TestError> {
    let accents = static_layout(
        "xx-accents",
        ["qwertyuiop", "asdfghjkl", "zxcvbnm"],
        &[("a", "à")],
        &[],
    );
    let mut letter_host = host_at(Placement::FullWidth, vec![accents])?;
    long_press(&mut letter_host, "a")?;
    let letter_entry = bounds(&letter_host, &Role::MenuItem, "à")?;
    let letter = only_label(&letter_host, "à", letter_entry);
    let mut host = host_at(Placement::FullWidth, vec![with_narrow_word_key()])?;
    long_press(&mut host, KEY_WORD.label)?;
    let entry = bounds(&host, &Role::MenuItem, MORE_WORD.label)?;
    assert_smaller_than_a_letter_within(&host, MORE_WORD.label, entry, letter);
    Ok(())
}

#[test]
fn a_preview_shows_the_label_of_its_key_rather_than_the_text_it_types() -> Result<(), TestError> {
    let layout = with_key_for_m(Typed::of(MIRRORED), CHARACTER);
    let mut host = host_at(Placement::FullWidth, vec![layout])?;
    let bubble = held_with_preview(&mut host, MIRRORED.label)?;
    assert_eq!(painted_inside(&host, MIRRORED.label, bubble).len(), 1);
    assert_eq!(
        painted_inside(&host, MIRRORED.text, bubble),
        Vec::<Rect>::new()
    );
    Ok(())
}
