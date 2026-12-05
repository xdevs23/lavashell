// SPDX-License-Identifier: GPL-3.0-only
use super::boundary_comparison::{Boundary, grower, held_in, holder, linear};
use super::material_motion::painted_fills;
use super::shared_motion::at;
use super::*;
use crate::geometry::{Axis, Color};
use lavashell_enum_values::enum_with_values;

enum_with_values! {
    #[derive(Clone, Copy, Debug)]
    enum Departing {
        SharedChild,
        HolderOfASharedChild,
    }

    const ALL;
}

enum_with_values! {
    #[derive(Clone, Copy, Debug)]
    enum Move {
        GrowAbove,
        ShiftViewport,
    }

    const ALL;
}

fn shared_card(ui: &mut Ui, transition: &Transition) {
    let card = Modifier::new()
        .background(Color::WHITE)
        .transition(*transition);
    ui.shared("card", card, |ui| {
        ui.spacer(60.dp(), 40.dp(), Modifier::new());
    });
}

fn fading_out() -> Transition {
    Transition::new(linear(1000)).exit(Presence::fade())
}

fn departing(ui: &mut Ui, departing: Departing, boundary: Boundary, shown: &State<bool>) {
    let shown = shown.clone();
    match departing {
        Departing::SharedChild => holder(ui, boundary, move |ui| {
            if shown.get() {
                shared_card(ui, &fading_out());
            }
        }),
        Departing::HolderOfASharedChild => {
            if shown.get() {
                let root = Modifier::new().transition(fading_out());
                held_in(ui, boundary, root, |ui| {
                    shared_card(ui, &Transition::new(linear(1000)));
                });
            }
        }
    }
}

fn shown_while_moved_during_the_exit(
    departing_node: Departing,
    change: Move,
    boundary: Boundary,
) -> Result<Vec<Vec<Rect>>, TestError> {
    let grown = State::new(30.dp());
    let visible = State::new(true);
    let (height, shown) = (grown.clone(), visible.clone());
    let mut view = View::new(crate::platform::fixture::facts(), move |ui| {
        let (height, shown) = (height.clone(), shown.clone());
        ui.layout(Axis::Vertical, Modifier::new(), move |ui| {
            grower(ui, &height);
            let shown = shown.clone();
            ui.layout(Axis::Vertical, Modifier::new(), move |ui| {
                departing(ui, departing_node, boundary, &shown);
            });
        });
    });
    let mut scene = Scene::default();
    at(&mut scene, &mut view, 0)?;
    visible.set(false);
    at(&mut scene, &mut view, 0)?;
    match change {
        Move::GrowAbove => grown.set(130.dp()),
        Move::ShiftViewport => view.set_viewport_origin(Point::new(0.dp(), 100.dp())),
    }
    let mut shown = Vec::new();
    for ms in [250, 500, 750] {
        at(&mut scene, &mut view, ms)?;
        let fills = painted_fills(&scene.commands())?;
        shown.push(fills.into_iter().map(|fill| fill.rect).collect());
    }
    Ok(shown)
}

#[test]
fn a_leaving_shared_node_in_a_moved_component_heads_for_its_new_place_like_outside() -> TestResult {
    for departing in Departing::ALL {
        for change in Move::ALL {
            let component =
                shown_while_moved_during_the_exit(departing, change, Boundary::Component)?;
            let plain = shown_while_moved_during_the_exit(departing, change, Boundary::Plain)?;
            assert_eq!(component, plain, "{departing:?} after {change:?}");
            assert_ne!(component[0], component[2], "{departing:?} after {change:?}");
        }
    }
    Ok(())
}
