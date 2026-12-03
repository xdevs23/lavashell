// SPDX-License-Identifier: GPL-3.0-only
use super::*;
use crate::effects::{ShaderFill, ShaderFillId};
use crate::geometry::{Axis, Color};
use crate::scene::tree::Change;
use crate::shape::RoundedRect;

const WAVES: ShaderFillId = ShaderFillId(3);

fn waves(time: f64) -> ShaderFill {
    ShaderFill {
        id: WAVES,
        parameters: vec![time, 0.5],
    }
}

fn shader_fills(commands: Vec<DrawCommand>) -> Vec<(RoundedRect, ShaderFill)> {
    (commands.into_iter())
        .filter_map(|command| match command {
            DrawCommand::ShaderFill { shape, fill } => Some((shape, fill)),
            _ => None,
        })
        .collect()
}

#[test]
fn a_node_fills_its_rounded_bounds_through_its_shader_fill() -> TestResult {
    let corners = Corners::all(12.dp());
    let mut scene = Scene::default();
    let mut view = View::new(crate::platform::fixture::facts(), move |ui| {
        ui.spacer(
            120.dp(),
            80.dp(),
            Modifier::new().shader_fill(waves(0.25), corners),
        );
    });
    advance(&mut scene, &mut view, WINDOW_SIZE, 0)?;
    let bounds = Rect::new(Dp::ZERO, Dp::ZERO, 120.dp(), 80.dp());
    assert_eq!(
        shader_fills(scene.commands()),
        [(RoundedRect::new(bounds, corners), waves(0.25))]
    );
    Ok(())
}

#[test]
fn a_canvas_places_its_shader_fill_at_its_own_origin() -> TestResult {
    let mut scene = Scene::default();
    let mut view = View::new(crate::platform::fixture::facts(), move |ui| {
        ui.layout(Axis::Vertical, Modifier::new(), |ui| {
            ui.spacer(10.dp(), 30.dp(), Modifier::new());
            ui.canvas(Size::new(60.dp(), 40.dp()), Modifier::new(), |drawing| {
                let inner = Rect::new(5.dp(), 4.dp(), 50.dp(), 30.dp());
                drawing.shader_fill(RoundedRect::new(inner, Corners::all(6.dp())), waves(1.0));
            });
        });
    });
    advance(&mut scene, &mut view, WINDOW_SIZE, 0)?;
    let placed = Rect::new(5.dp(), 34.dp(), 50.dp(), 30.dp());
    assert_eq!(
        shader_fills(scene.commands()),
        [(RoundedRect::new(placed, Corners::all(6.dp())), waves(1.0))]
    );
    Ok(())
}

#[test]
fn new_shader_parameters_repaint_only_their_node_and_unchanged_ones_repaint_nothing() -> TestResult
{
    let time = State::new(0.0);
    let read = time.clone();
    let mut scene = Scene::default();
    let mut view = View::new(crate::platform::fixture::facts(), move |ui| {
        ui.layout(Axis::Vertical, Modifier::new(), |ui| {
            ui.spacer(200.dp(), 20.dp(), Modifier::new().background(Color::WHITE));
            let shown = read.get();
            ui.spacer(
                200.dp(),
                100.dp(),
                Modifier::new().shader_fill(waves(shown), Corners::all(8.dp())),
            );
        });
    });
    advance(&mut scene, &mut view, WINDOW_SIZE, 0)?;
    time.set(1.5);
    let changed = frame(&mut scene, &mut view, WINDOW_SIZE, 16)?;
    let repainted = (changed.iter())
        .filter(|change| matches!(change, Change::SetContent { .. }))
        .count();
    assert_eq!(repainted, 1, "{} changes", changed.len());
    assert_eq!(
        (shader_fills(scene.commands()).into_iter())
            .map(|(_shape, fill)| fill)
            .collect::<Vec<_>>(),
        [waves(1.5)]
    );
    assert_eq!(frame(&mut scene, &mut view, WINDOW_SIZE, 32)?.len(), 0);
    Ok(())
}
