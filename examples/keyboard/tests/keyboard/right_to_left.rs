// SPDX-License-Identifier: GPL-3.0-only
use super::layouts::shows;
use super::{Play, near, platform, query, settled, shot, showing, touch_key};
use lavashell::keyboard::{Key, Layout, Page, Shift, ShippedLayouts, Typed};
use lavashell::prelude::*;
use lavashell_example_recordings::Error;
use lavashell_example_recordings::Start;
use lavashell_example_recordings::keyboard::stage::{QUERY, key_bounds, press_key, touch};
use lavashell_example_recordings::testing::node;
use lavashell_on_screen_keyboard::{CopyKey, copy, model::Demo};
use lavashell_test_fixtures::input_time_at_millis;

const RIGHT_TO_LEFT: [(&Layout, &str); 3] = [
    (ShippedLayouts::AR_ARABIC, "arabic"),
    (ShippedLayouts::FA_FARSI, "farsi"),
    (ShippedLayouts::HE_HEBREW, "hebrew"),
];

fn letter_rows(layout: &Layout) -> Vec<Vec<Typed>> {
    (layout.rows(Page::Letters, Shift::Off).iter())
        .map(|row| {
            (row.iter())
                .filter_map(|slot| match slot.key {
                    Some(Key::Typed(typed)) => Some(typed),
                    _ => None,
                })
                .collect()
        })
        .collect()
}

const ZERO_WIDTH_NON_JOINER: &str = "\u{200C}";

fn letter_where(
    play: &mut Play,
    layout: &'static Layout,
    wanted: impl Fn(&Typed) -> bool,
) -> Option<Typed> {
    let letter = (letter_rows(layout).into_iter().flatten()).find(wanted);
    play.check(Start::NEXT, move |_, _, _| {
        assert!(letter.is_some(), "{} has the letter", layout.id);
        Ok(())
    });
    letter
}

fn cancel_touch() -> impl FnOnce(&mut View, Viewport, &Demo) -> Result<(), Error> {
    |view, _, _| {
        view.input(InputEvent::TouchCancel(touch(1)));
        Ok(())
    }
}

fn rows_in_physical_order(
    layout: &'static Layout,
) -> impl FnOnce(&View, Viewport, &Demo) -> Result<(), Error> {
    move |view, _, _| {
        for row in letter_rows(layout) {
            let lefts = (row.iter())
                .map(|typed| Ok(key_bounds(view, typed.output.label)?.x))
                .collect::<Result<Vec<_>, Error>>()?;
            assert!(
                lefts.is_sorted_by(|left, right| left < right),
                "{}: {lefts:?}",
                layout.id
            );
        }
        Ok(())
    }
}

fn directed(
    direction: LayoutDirection,
) -> impl FnOnce(&mut View, Viewport, &Demo) -> Result<(), Error> {
    move |view, _, _| {
        platform(view, |facts| facts.layout_direction = direction);
        Ok(())
    }
}

fn shown(layout: &'static Layout) -> impl FnOnce(&mut View, Viewport, &Demo) -> Result<(), Error> {
    move |_, _, demo| {
        demo.layout.set(layout);
        Ok(())
    }
}

pub(super) fn layouts(play: &mut Play) {
    play.push(settled(), |_, _, demo| {
        (demo.settings).update(|settings| {
            (settings.layouts).extend(RIGHT_TO_LEFT.map(|(layout, _)| layout));
        });
        Ok(())
    });
    play.push(settled(), directed(LayoutDirection::RightToLeft));
    for (layout, name) in RIGHT_TO_LEFT {
        play.push(settled(), shown(layout));
        play.check(settled(), shows(layout));
        play.check(settled(), rows_in_physical_order(layout));
        shot(play, settled(), &format!("right-to-left-{name}"));
    }
    play.push(settled(), |view, _, _| {
        press_key(view, copy(CopyKey::Symbols))
    });
    shot(play, settled(), "right-to-left-hebrew-symbols");
    play.push(settled(), |view, _, _| {
        press_key(view, copy(CopyKey::Letters))
    });
    play.push(settled(), directed(LayoutDirection::LeftToRight));
    play.check(settled(), rows_in_physical_order(ShippedLayouts::HE_HEBREW));
    shot(play, settled(), "left-to-right-hebrew");
    play.push(settled(), directed(LayoutDirection::RightToLeft));
}

pub(super) fn typing_and_popups(play: &mut Play) {
    let layout = ShippedLayouts::AR_ARABIC;
    let Some(letter) = letter_where(play, layout, |typed| !typed.more.is_empty()) else {
        return;
    };
    let (label, text) = (letter.output.label, letter.output.text);
    play.push(settled(), shown(layout));
    play.check(settled(), shows(layout));
    play.push(settled(), move |view, _, _| {
        touch_key(view, label, InputEvent::TouchDown, input_time_at_millis(0))
    });
    play.check(showing(CopyKey::MoreLetters), move |view, _, _| {
        let key = key_bounds(view, label)?;
        let strip = node(view, &Role::Menu, copy(CopyKey::MoreLetters))?.bounds;
        assert!(near(strip.x, key.x), "{strip:?} starts over {key:?}");
        Ok(())
    });
    shot(play, Start::NEXT, "right-to-left-arabic-more-letters");
    play.push(Start::NEXT, cancel_touch());
    play.check(settled(), query(QUERY.to_owned()));
    play.push(settled(), move |view, _, _| press_key(view, label));
    play.check(settled(), query(format!("{QUERY}{text}")));
    play.push(settled(), |view, _, _| {
        press_key(view, copy(CopyKey::Delete))
    });
    play.check(settled(), query(QUERY.to_owned()));
    play.push(settled(), |view, _, _| {
        touch_key(
            view,
            copy(CopyKey::Globe),
            InputEvent::TouchDown,
            input_time_at_millis(0),
        )
    });
    shot(
        play,
        showing(CopyKey::KeyboardLayouts),
        "right-to-left-globe-list",
    );
    play.push(Start::NEXT, cancel_touch());
}

pub(super) fn word_labels(play: &mut Play) {
    let layout = ShippedLayouts::FA_FARSI;
    let Some(joiner) = letter_where(play, layout, |typed| {
        typed.output.text == ZERO_WIDTH_NON_JOINER
    }) else {
        return;
    };
    let label = joiner.output.label;
    play.push(settled(), shown(layout));
    play.check(settled(), shows(layout));
    play.push(settled(), move |view, _, _| {
        touch_key(view, label, InputEvent::TouchDown, input_time_at_millis(0))
    });
    shot(
        play,
        showing(CopyKey::MoreLetters),
        "right-to-left-farsi-non-joiner-more-letters",
    );
    play.push(Start::NEXT, cancel_touch());
    play.check(settled(), query(QUERY.to_owned()));
}
