// SPDX-License-Identifier: GPL-3.0-only
use super::*;
use crate::geometry::{Axis, Color};
use crate::platform::{LAYOUT_DIRECTION, LayoutDirection};
use crate::ui::{Align, Ui};

fn facts_in(layout_direction: LayoutDirection) -> PlatformFacts {
    PlatformFacts {
        layout_direction,
        ..crate::platform::fixture::facts()
    }
}

fn filled(ui: &mut Ui, width: f64) {
    ui.spacer(
        width.dp(),
        20.dp(),
        Modifier::new().background(Color::WHITE),
    );
}

fn row(ui: &mut Ui) {
    let full_width = Modifier::new().width(WINDOW_SIZE.width).gap(10.dp());
    ui.layout(Axis::Horizontal, full_width, |ui| {
        filled(ui, 50.0);
        filled(ui, 30.0);
    });
}

fn card(left: f64, top: f64, width: f64) -> Rect {
    Rect::new(left.dp(), top.dp(), width.dp(), 20.dp())
}

#[test]
fn a_row_places_its_first_child_at_the_right_once_the_platform_turns_right_to_left() -> TestResult {
    let mut view = View::new(facts_in(LayoutDirection::LeftToRight), row);
    let mut scene = Scene::default();
    let left_to_right = fill_bounds(&mut scene, &mut view, WINDOW_SIZE)?;
    assert_eq!(left_to_right, [card(0.0, 0.0, 50.0), card(60.0, 0.0, 30.0)]);
    view.provide_platform(facts_in(LayoutDirection::RightToLeft));
    let right_to_left = fill_bounds(&mut scene, &mut view, WINDOW_SIZE)?;
    assert_eq!(
        right_to_left,
        [card(450.0, 0.0, 50.0), card(410.0, 0.0, 30.0)]
    );
    Ok(())
}

#[test]
fn a_column_aligns_its_children_at_the_start_on_the_right_in_a_right_to_left_layout() -> TestResult
{
    let mut view = View::new(facts_in(LayoutDirection::RightToLeft), |ui| {
        let column = (Modifier::new().width(WINDOW_SIZE.width)).align_items(Align::Start);
        ui.layout(Axis::Vertical, column, |ui| {
            filled(ui, 50.0);
            filled(ui, 30.0);
        });
    });
    let fills = fill_bounds(&mut Scene::default(), &mut view, WINDOW_SIZE)?;
    assert_eq!(fills, [card(450.0, 0.0, 50.0), card(470.0, 20.0, 30.0)]);
    Ok(())
}

#[test]
fn a_provided_layout_direction_replaces_the_platform_one_inside_it() -> TestResult {
    let mut view = View::new(facts_in(LayoutDirection::RightToLeft), |ui| {
        ui.provide(&LAYOUT_DIRECTION, LayoutDirection::LeftToRight, row);
    });
    let fills = fill_bounds(&mut Scene::default(), &mut view, WINDOW_SIZE)?;
    assert_eq!(fills, [card(0.0, 0.0, 50.0), card(60.0, 0.0, 30.0)]);
    Ok(())
}
