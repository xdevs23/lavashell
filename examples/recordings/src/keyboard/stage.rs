// SPDX-License-Identifier: GPL-3.0-only
use crate::Error;
use lavashell::core::accessibility::AccessibleNode;
use lavashell::core::view::press_and_release_at;
use lavashell::prelude::*;
use lavashell_example_support::node;
use lavashell_on_screen_keyboard::{
    model::Demo,
    scene::{FIELD, FIELD_TEXT},
};

pub const QUERY: &str = "mara vale glasshouse live at the harbour sessions extended";

#[must_use]
pub fn touch(point: i32) -> TouchId {
    TouchId { seat: 0, point }
}

#[must_use]
pub fn finger(time: InputTime, point: i32, at: Point) -> TouchSample {
    TouchSample::finger(touch(point), at, time)
}

pub fn panel<'v>(view: &'v View, demo: &Demo) -> Result<&'v AccessibleNode, Error> {
    let name = (demo.settings).with(|settings| settings.text.keyboard.clone());
    Ok(node(view, &Role::Group, &name)?)
}

pub fn key_bounds(view: &View, name: &str) -> Result<Rect, Error> {
    Ok(node(view, &Role::Button, name)?.bounds)
}

pub fn key(view: &View, name: &str) -> Result<Point, Error> {
    Ok(key_bounds(view, name)?.center())
}

#[must_use]
pub fn key_name(demo: &Demo, character: char) -> String {
    match character {
        ' ' => (demo.settings).with(|settings| settings.text.space.clone()),
        letter => letter.to_string(),
    }
}

pub fn press_key(view: &mut View, name: &str) -> Result<(), Error> {
    let at = key(view, name)?;
    press_and_release_at(view, at);
    Ok(())
}

pub fn press_field_end(view: &mut View, pixel: Dp) -> Result<(), Error> {
    let at = field_end(view, pixel)?;
    press_and_release_at(view, at);
    Ok(())
}

pub fn field_end(view: &View, pixel: Dp) -> Result<Point, Error> {
    let field = (view.bounds_of(&FIELD)).ok_or(Error::MissingField)?;
    let text = field.inset(FIELD_TEXT);
    Ok(Point::new(text.x + text.width - pixel, text.center().y))
}
