// SPDX-License-Identifier: GPL-3.0-only
use super::boundary_comparison::{Boundary, grower, holder, linear};
use super::material_motion::painted_fills;
use super::selection::{Shaped, field_id, padded_field};
use super::*;
use crate::frame::FrameTime;
use crate::geometry::{Axis, Color, Viewport};
use crate::scene::{DrawCommand, Transform};
use crate::shape::{Shape, UnionMember};
use crate::units::ScaleFactor;
use crate::view::test_scene::replay;
use std::time::Duration;

pub(super) const MOMENTS: [u64; 5] = [0, 250, 500, 750, 1000];

pub(super) fn at(scene: &mut Scene, view: &mut View, ms: u64) -> TestResult {
    show_frame(scene, view, WINDOW_SIZE, ms)
}

const ISLAND: Corners = Corners::all(Dp::new(20.0));

fn island_group(ui: &mut Ui) {
    let group = Modifier::new().material_group(Material::new(Color::WHITE), 24.dp());
    ui.layout(Axis::Horizontal, group, |ui| {
        let island = Modifier::new()
            .island(ISLAND)
            .tag("island")
            .transition(linear(1000));
        ui.shared("island", island, |ui| {
            ui.spacer(80.dp(), 40.dp(), Modifier::new());
        });
    });
}

fn group_outline(commands: &[DrawCommand]) -> Result<Vec<Rect>, TestError> {
    let (affine, union) = (replay(commands)?.into_iter())
        .find_map(|(affine, command)| match command {
            DrawCommand::Fill {
                shape: Shape::Union(union),
                ..
            } => Some((affine, union)),
            _ => None,
        })
        .required("a group fill over its islands")?;
    let transform = Transform::try_of(affine).required("a group fill without rotation")?;
    (union.members().iter())
        .map(|member| match member {
            UnionMember::Rounded(island) => Ok(transform.rect(island.rect)),
            UnionMember::Contour(_) | UnionMember::Hollow(_) => {
                Err(TestError::Absent("a rounded island"))
            }
        })
        .collect()
}

struct Outlined {
    outlines: Vec<Vec<Rect>>,
    islands: Vec<Rect>,
    requested: Vec<bool>,
    reused: u64,
}

fn outlined_while_the_island_flies(boundary: Boundary) -> Result<Outlined, TestError> {
    let grown = State::new(30.dp());
    let height = grown.clone();
    let mut view = View::new(crate::platform::fixture::facts(), move |ui| {
        let height = height.clone();
        ui.layout(Axis::Vertical, Modifier::new(), move |ui| {
            grower(ui, &height);
            holder(ui, boundary, island_group);
        });
    });
    let mut scene = Scene::default();
    at(&mut scene, &mut view, 0)?;
    let reused = view.stats().reused_components;
    grown.set(130.dp());
    let mut outlined = Outlined {
        outlines: Vec::new(),
        islands: Vec::new(),
        requested: Vec::new(),
        reused: 0,
    };
    for ms in MOMENTS {
        at(&mut scene, &mut view, ms)?;
        outlined.outlines.push(group_outline(&scene.commands())?);
        outlined.islands.push(view.tagged_bounds(&"island")?);
        outlined.requested.push(view.needs_visual_frame());
    }
    outlined.reused = view.stats().reused_components - reused;
    Ok(outlined)
}

#[test]
fn a_shared_island_flying_in_a_reused_component_keeps_its_group_outline_around_it() -> TestResult {
    let component = outlined_while_the_island_flies(Boundary::Component)?;
    let plain = outlined_while_the_island_flies(Boundary::Plain)?;
    assert_eq!(component.outlines, plain.outlines);
    assert_eq!(component.islands, plain.islands);
    for (outline, island) in component.outlines.iter().zip(&component.islands) {
        assert_eq!(outline, std::slice::from_ref(island));
    }
    assert_ne!(component.islands[1], component.islands[3]);
    assert_eq!(component.requested, [true, true, true, true, false]);
    assert!(component.reused > 0);
    Ok(())
}

fn growing_from_half() -> Modifier {
    let entering = Presence::default().scale(crate::constant!(ScaleFactor::try_new(0.5)));
    Modifier::new().transition(Transition::new(linear(1000)).enter(entering))
}

fn scaling_field(ui: &mut Ui) {
    ui.shared("card", growing_from_half(), |ui| {
        padded_field(ui, Modifier::new());
    });
}

struct Pressed {
    caret: std::ops::Range<usize>,
    reused: u64,
}

fn caret_after_a_press_while_the_field_scales(
    boundary: Boundary,
    ms: u64,
) -> Result<Pressed, TestError> {
    let mut view = View::new(crate::platform::fixture::facts(), move |ui| {
        ui.key("scaling", growing_from_half(), move |ui| {
            holder(ui, boundary, scaling_field);
        });
    });
    let mut scene = Scene::default();
    let frame = |scene: &mut Scene, view: &mut View, ms: u64| {
        let time = Duration::from_millis(ms);
        let timing = FrameTime {
            now: time,
            presentation: time,
            ..FrameTime::default()
        };
        let window = Viewport::new(WINDOW_SIZE, Density::ONE);
        advance_with_timing(scene.at(ms), view, window, &mut Shaped, timing)
    };
    frame(&mut scene, &mut view, 0)?;
    let reused = view.stats().reused_components;
    frame(&mut scene, &mut view, ms)?;
    let reused = view.stats().reused_components - reused;
    view.record_presentation(Duration::from_millis(ms));
    let field = view.tagged_bounds(&"field")?;
    let past_the_first_letter = Point::new(field.x + field.width * 0.25, field.center().y);
    press_and_release_at(&mut view, past_the_first_letter);
    let id = field_id(&view)?;
    Ok(Pressed {
        caret: view.editing.edits[&id].selection(),
        reused,
    })
}

#[test]
fn a_press_in_a_scaling_shared_node_of_a_reused_component_places_the_caret_like_outside()
-> TestResult {
    for ms in [250, 500, 750] {
        let component = caret_after_a_press_while_the_field_scales(Boundary::Component, ms)?;
        let plain = caret_after_a_press_while_the_field_scales(Boundary::Plain, ms)?;
        assert_eq!(component.caret, plain.caret, "{ms} ms");
        assert_eq!(component.caret, 1..1, "{ms} ms");
        assert_eq!(component.reused, 1, "{ms} ms");
    }
    Ok(())
}

const EXIT_MS: u64 = 1000;

const WHILE_EXITING: [u64; 4] = [0, 250, 500, 750];

#[derive(Clone, Copy, Debug)]
enum Leaving {
    Island,
    InsideABlur,
}

fn leaving_card(ui: &mut Ui, leaving: Leaving, shown: &State<bool>) {
    if !shown.get() {
        return;
    }
    let transition = Transition::new(linear(EXIT_MS)).exit(Presence::fade());
    let card = Modifier::new()
        .background(Color::WHITE)
        .transition(transition);
    let card = match leaving {
        Leaving::Island => card.island(ISLAND),
        Leaving::InsideABlur => card,
    };
    ui.shared("leaving", card, |ui| {
        ui.spacer(60.dp(), 40.dp(), Modifier::new());
    });
}

fn leaving_node(ui: &mut Ui, leaving: Leaving, shown: &State<bool>) {
    match leaving {
        Leaving::Island => leaving_card(ui, leaving, shown),
        Leaving::InsideABlur => {
            let shown = shown.clone();
            let blurred = Modifier::new().blur(2.dp()).size(100.dp(), 100.dp());
            ui.layout(Axis::Vertical, blurred, move |ui| {
                leaving_card(ui, leaving, &shown);
            });
        }
    }
}

struct LeavingFrames {
    requested: Vec<bool>,
    opacities: Vec<f64>,
}

fn painted_opacity(scene: &Scene) -> f64 {
    (scene.commands().iter())
        .filter_map(|command| match command {
            DrawCommand::Opacity(opacity) => Some(*opacity),
            _ => None,
        })
        .product()
}

fn shown_while_leaving(leaving: Leaving, boundary: Boundary) -> Result<LeavingFrames, TestError> {
    let visible = State::new(true);
    let kept = visible.clone();
    let mut view = View::new(crate::platform::fixture::facts(), move |ui| {
        let kept = kept.clone();
        holder(ui, boundary, move |ui| leaving_node(ui, leaving, &kept));
    });
    let mut scene = Scene::default();
    at(&mut scene, &mut view, 0)?;
    visible.set(false);
    let mut frames = LeavingFrames {
        requested: Vec::new(),
        opacities: Vec::new(),
    };
    for ms in WHILE_EXITING {
        at(&mut scene, &mut view, ms)?;
        let fills = painted_fills(&scene.commands())?;
        assert_eq!(fills.len(), 1, "{leaving:?} in {boundary:?} at {ms} ms");
        frames.requested.push(view.needs_visual_frame());
        frames.opacities.push(painted_opacity(&scene));
    }
    at(&mut scene, &mut view, EXIT_MS)?;
    at(&mut scene, &mut view, EXIT_MS)?;
    frames.requested.push(view.needs_visual_frame());
    Ok(frames)
}

fn linear_fade_while_exiting() -> [f64; 4] {
    let exit = Duration::from_millis(EXIT_MS);
    WHILE_EXITING.map(|ms| 1.0 - Duration::from_millis(ms).div_duration_f64(exit))
}

#[test]
fn a_leaving_shared_node_painted_every_frame_requests_frames_until_its_exit_ends() -> TestResult {
    for boundary in Boundary::ALL {
        let frames = shown_while_leaving(Leaving::Island, boundary)?;
        assert_eq!(
            frames.requested,
            [true, true, true, true, false],
            "{boundary:?}"
        );
        assert_eq!(
            frames.opacities,
            linear_fade_while_exiting(),
            "{boundary:?}"
        );
    }
    Ok(())
}

#[test]
fn a_leaving_shared_node_inside_a_blur_plays_its_exit_in_its_slot() -> TestResult {
    for boundary in Boundary::ALL {
        let frames = shown_while_leaving(Leaving::InsideABlur, boundary)?;
        assert_eq!(frames.requested, [false; 5], "{boundary:?}");
        assert_eq!(
            frames.opacities,
            linear_fade_while_exiting(),
            "{boundary:?}"
        );
    }
    Ok(())
}
