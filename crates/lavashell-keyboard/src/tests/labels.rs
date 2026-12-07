// SPDX-License-Identifier: GPL-3.0-only
use super::painted::{painted, previews};
use super::popups::{bounds, host_at};
use super::*;

const MIRRORED: Output = Output {
    label: "(",
    text: ")",
};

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

fn painted_inside(host: &Host, label: &str, room: Rect) -> Vec<Rect> {
    let painted_labels = painted(&host.scene, &|command| match command {
        DrawCommand::Text { text, rect, .. } if text == label => Some(*rect),
        _ => None,
    });
    (painted_labels.into_iter())
        .filter(|rect| room.contains(rect.center()))
        .collect()
}

fn held_with_preview(host: &mut Host, label: &str) -> Result<Rect, TestError> {
    let key = bounds(host, &Role::Button, label)?;
    host.view
        .input(InputEvent::TouchDown(finger(1, key.center())));
    host.frame()?;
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
