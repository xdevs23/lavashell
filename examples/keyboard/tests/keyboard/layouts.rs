// SPDX-License-Identifier: GPL-3.0-only
use super::{Play, platform, query, settled, shot, showing, touch_key};
use icu_locale_core::langid;
use lavashell::keyboard::{Layout, ShippedLayouts};
use lavashell::prelude::*;
use lavashell_example_recordings::Error;
use lavashell_example_recordings::Start;
use lavashell_example_recordings::keyboard::stage::{QUERY, finger, press_key, touch};
use lavashell_example_recordings::testing::node;
use lavashell_on_screen_keyboard::{CopyKey, copy, model::Demo};
use lavashell_test_fixtures::input_time_at_millis;
use lavashell_test_fixtures::press_and_release_at;

fn press_globe(view: &mut View, _: Viewport, _: &Demo) -> Result<(), Error> {
    press_key(view, copy(CopyKey::Globe))
}

pub(super) fn shows(
    layout: &'static Layout,
) -> impl FnOnce(&View, Viewport, &Demo) -> Result<(), Error> {
    move |view, _, demo| {
        assert_eq!(demo.layout.get().id, layout.id);
        let space = node(view, &Role::Button, copy(CopyKey::Space))?;
        assert_eq!(
            space.value,
            Some(AccessibleValue::Text(layout.name.to_string()))
        );
        Ok(())
    }
}

fn layouts_menu(shown: bool) -> impl FnOnce(&View, Viewport, &Demo) -> Result<(), Error> {
    move |view, _, _| {
        let menu = node(view, &Role::Menu, copy(CopyKey::KeyboardLayouts));
        assert_eq!(menu.is_ok(), shown);
        Ok(())
    }
}

pub(super) fn layouts(play: &mut Play) {
    for (layout, name) in [
        (ShippedLayouts::DE_QWERTZ, "deutsch"),
        (ShippedLayouts::PT_QWERTY, "portugues"),
        (ShippedLayouts::EN_QWERTY, "english"),
    ] {
        play.push(settled(), press_globe);
        play.check(settled(), shows(layout));
        shot(play, settled(), &format!("layout-{name}"));
    }
    play.push(settled(), |view, _, demo| {
        (demo.settings).update(|settings| settings.layouts.push(ShippedLayouts::FR_AZERTY));
        platform(view, |facts| facts.locales.push(langid!("fr")));
        demo.layout.set(ShippedLayouts::FR_AZERTY);
        Ok(())
    });
    play.check(settled(), shows(ShippedLayouts::FR_AZERTY));
    shot(play, settled(), "layout-francais");
    play.push(settled(), |view, _, demo| {
        (demo.settings).update(|settings| {
            (settings.layouts).retain(|layout| *layout != ShippedLayouts::FR_AZERTY);
        });
        platform(view, |facts| {
            facts.locales.retain(|locale| *locale != langid!("fr"));
        });
        demo.layout.set(ShippedLayouts::EN_QWERTY);
        Ok(())
    });
    play.push(settled(), press_globe);
    play.push(settled(), |view, _, _| {
        touch_key(
            view,
            "Switch layout",
            InputEvent::TouchDown,
            input_time_at_millis(0),
        )
    });
    play.push(showing(CopyKey::KeyboardLayouts), |view, _, _| {
        touch_key(
            view,
            "Switch layout",
            InputEvent::TouchUp,
            input_time_at_millis(100),
        )
    });
    play.check(Start::NEXT, layouts_menu(true));
    shot(play, settled(), "globe-list");
    play.push(settled(), |view, _, _| {
        let portuguese = node(view, &Role::MenuItem, "Português")?.bounds.center();
        press_and_release_at(view, portuguese);
        Ok(())
    });
    play.check(settled(), layouts_menu(false));
    play.check(Start::NEXT, shows(ShippedLayouts::PT_QWERTY));
    play.push(Start::NEXT, press_globe);
    play.push(Start::NEXT, press_globe);
    play.check(settled(), shows(ShippedLayouts::DE_QWERTZ));
}

pub(super) fn further_letters(play: &mut Play) {
    let more_letters = || showing(CopyKey::MoreLetters);
    play.push(settled(), |view, _, _| {
        touch_key(view, "a", InputEvent::TouchDown, input_time_at_millis(0))
    });
    shot(play, more_letters(), "accents-deutsch-a");
    play.push(Start::NEXT, |view, _, _| {
        touch_key(view, "a", InputEvent::TouchUp, input_time_at_millis(100))
    });
    play.push(Start::NEXT, |view, _, _| {
        press_key(view, copy(CopyKey::Delete))
    });
    play.push(Start::NEXT, press_globe);
    play.push(settled(), |view, _, _| {
        touch_key(view, "c", InputEvent::TouchDown, input_time_at_millis(0))
    });
    shot(play, more_letters(), "accents-portugues-c");
    play.push(Start::NEXT, |view, _, _| {
        view.input(InputEvent::TouchCancel(touch(1)));
        Ok(())
    });
    play.push(settled(), |view, _, _| {
        touch_key(view, "e", InputEvent::TouchDown, input_time_at_millis(0))
    });
    shot(play, more_letters(), "accents-portugues-e");
    play.push(Start::NEXT, |view, _, _| {
        let circumflex = node(view, &Role::MenuItem, "ê")?.bounds.center();
        view.input(InputEvent::TouchMove(finger(
            input_time_at_millis(50),
            1,
            circumflex,
        )));
        view.input(InputEvent::TouchUp(finger(
            input_time_at_millis(100),
            1,
            circumflex,
        )));
        Ok(())
    });
    play.check(Start::NEXT, query(format!("{QUERY}ê")));
    play.push(Start::NEXT, |view, _, _| {
        press_key(view, copy(CopyKey::Delete))
    });
    play.check(Start::NEXT, query(QUERY.to_owned()));
    play.push(Start::NEXT, press_globe);
    play.check(settled(), shows(ShippedLayouts::EN_QWERTY));
}
