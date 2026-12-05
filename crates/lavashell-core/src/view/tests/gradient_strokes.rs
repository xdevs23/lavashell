// SPDX-License-Identifier: GPL-3.0-only
use super::*;
use crate::brush::Brush;
use crate::geometry::{Axis, Color};
use crate::gradient::{ColorStop, Gradient, GradientKind};
use crate::style::{BorderStyle, InteractionAppearance, StateStyles};
use crate::units::NonNegativeDp;

const NODE: Size = Size::new(Dp::new(100.0), Dp::new(40.0));

fn shine() -> Gradient {
    let kind = GradientKind::Radial {
        center: Point::new(10.dp(), 5.dp()),
        radius: 30.dp(),
    };
    let stops = [Color::WHITE, Color::TRANSPARENT];
    Gradient::new(kind, stops.map(|color| ColorStop::new(0.0, color)))
}

fn shine_border() -> BorderStyle {
    BorderStyle {
        brush: shine().into(),
        width: crate::constant!(NonNegativeDp::try_new(Dp::new(2.0))),
        radius: 4.dp(),
    }
}

fn stroke_centers(commands: &[DrawCommand]) -> Vec<Point> {
    (commands.iter())
        .filter_map(|command| match command {
            DrawCommand::Stroke { stroke, .. } => match &stroke.brush {
                Brush::Gradient(Gradient {
                    kind: GradientKind::Radial { center, .. },
                    ..
                }) => Some(*center),
                Brush::Gradient(_) | Brush::Solid(_) => None,
            },
            _ => None,
        })
        .collect()
}

#[test]
fn gradient_strokes_are_placed_in_the_coordinates_of_their_node() -> TestResult {
    let stroke = Stroke::new(shine(), 2.dp())?;
    let mut view = View::new(crate::platform::fixture::facts(), move |ui| {
        ui.layout(Axis::Vertical, Modifier::new(), |ui| {
            ui.spacer(NODE.width, NODE.height, Modifier::new());
            let border = Modifier::new().border(shine(), 2.dp(), Corners::all(4.dp()));
            ui.spacer(NODE.width, NODE.height, border);
            let material = Material::new(Color::TRANSPARENT).border(stroke.clone());
            let bordered = Modifier::new().material(material, Corners::all(4.dp()));
            ui.spacer(NODE.width, NODE.height, bordered);
            let stroke = stroke.clone();
            ui.canvas(NODE, Modifier::new(), move |drawing| {
                drawing.stroke(
                    Rect::new(Dp::ZERO, Dp::ZERO, NODE.width, NODE.height),
                    stroke.clone(),
                );
            });
            let outlined =
                StateStyles::new(|_| InteractionAppearance::default().outline(shine_border()));
            ui.spacer(
                NODE.width,
                NODE.height,
                Modifier::new().state_styles(outlined),
            );
            ui.layout(
                Axis::Vertical,
                Modifier::new().focus_within(shine_border()),
                |ui| {
                    ui.spacer(NODE.width, NODE.height, Modifier::new().on_activate(|_| {}));
                },
            );
        });
    });
    let mut scene = Scene::default();
    show_frame(&mut scene, &mut view, WINDOW_SIZE, 0)?;
    view.input(TAB);
    show_frame(&mut scene, &mut view, WINDOW_SIZE, 0)?;
    let below = |row: f64| Point::new(10.dp(), 5.dp() + NODE.height * row);
    assert_eq!(
        stroke_centers(&scene.commands()),
        [below(1.0), below(2.0), below(3.0), below(4.0), below(5.0)]
    );
    Ok(())
}
