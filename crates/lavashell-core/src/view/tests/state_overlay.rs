// SPDX-License-Identifier: GPL-3.0-only
use super::material_motion::linear;
use super::*;
use crate::color::samples::{BLUE, VIOLET};
use crate::float_asserts::assert_f64_eq;
use crate::geometry::{Axis, Color};
use crate::scene::Brush;
use crate::style::{
    BorderStyle, INTERACTION_STYLE, InteractionAppearance, InteractionState, InteractionStyle,
    StateStyles,
};
use crate::units::NonNegativeDp;

const TINT: Color = BLUE;
const OVERLAY: Color = VIOLET.with_alpha(0.5);
const BUTTON: Color = Color::rgb(0x30_30_30);
const CORNERS: Dp = Dp::new(8.0);
const OUTSIDE: Point = Point::new(Dp::new(400.0), Dp::new(280.0));

fn overlay_while_hovered_within(state: InteractionState) -> InteractionAppearance {
    let appearance = InteractionAppearance::default().tint(TINT, CORNERS);
    if state.pointer.is_hovered_within() {
        appearance.overlay(OVERLAY, CORNERS)
    } else {
        appearance
    }
}

fn transparent_overlay_at_rest(state: InteractionState) -> InteractionAppearance {
    let alpha = if state.pointer.is_hovered_within() {
        OVERLAY.alpha()
    } else {
        0.0
    };
    (InteractionAppearance::default().tint(TINT, CORNERS))
        .overlay(OVERLAY.with_alpha(alpha), CORNERS)
}

fn tint_only(_: InteractionState) -> InteractionAppearance {
    InteractionAppearance::default().tint(TINT, CORNERS)
}

fn card(styles: &StateStyles) -> Modifier {
    Modifier::new()
        .tag("card")
        .state_styles(styles.clone())
        .size(200.dp(), 100.dp())
        .padding(20.dp())
}

fn button(ui: &mut Ui) {
    let button = Modifier::new()
        .tag("button")
        .on_activate(|_| {})
        .background(BUTTON)
        .size(80.dp(), 40.dp());
    ui.layout(Axis::Vertical, button, |ui| {
        ui.text("label", Modifier::new().color(Color::WHITE));
    });
}

fn pressable_card(styles: StateStyles) -> impl FnMut(&mut Ui) + 'static {
    move |ui| ui.layout(Axis::Vertical, card(&styles).on_activate(|_| {}), button)
}

fn shown(compose: impl FnMut(&mut Ui) + 'static) -> Result<(View, Scene), TestError> {
    let mut view = View::new(crate::platform::fixture::facts(), compose);
    let mut scene = Scene::default();
    show_frame(&mut scene, &mut view, WINDOW_SIZE, 0)?;
    Ok((view, scene))
}

fn hover_button(view: &mut View, scene: &mut Scene, time_ms: u64) -> TestResult {
    view.input(InputEvent::Move(view.tagged_center(&"button")?));
    show_frame(scene, view, WINDOW_SIZE, time_ms)
}

#[derive(Debug, PartialEq)]
struct Fill {
    bounds: Rect,
    argb: u32,
}

fn fill(bounds: Rect, color: Color) -> Fill {
    Fill {
        bounds,
        argb: color.to_argb8(),
    }
}

struct Layers {
    below_label: Vec<(Rect, Color)>,
    above_label: Vec<(Rect, Color)>,
}

impl Layers {
    fn painted(scene: &Scene) -> Result<Self, TestError> {
        let commands = scene.commands();
        let label = (commands.iter())
            .position(
                |command| matches!(command, DrawCommand::Text { text, .. } if text == "label"),
            )
            .ok_or_else(|| TestError::NoText("label".to_owned()))?;
        Ok(Self {
            below_label: solid_fills(&commands[..label]),
            above_label: solid_fills(&commands[label..]),
        })
    }

    fn below_label(&self) -> Vec<Fill> {
        (self.below_label.iter())
            .map(|(bounds, color)| fill(*bounds, *color))
            .collect()
    }

    fn above_label(&self) -> Vec<Fill> {
        (self.above_label.iter())
            .map(|(bounds, color)| fill(*bounds, *color))
            .collect()
    }

    fn alpha_below(&self, bounds: Rect) -> Result<f64, TestError> {
        alpha_of(&self.below_label, bounds).required("a tint below the label")
    }

    fn alpha_above(&self, bounds: Rect) -> Result<f64, TestError> {
        alpha_of(&self.above_label, bounds).required("an overlay above the label")
    }
}

fn alpha_of(fills: &[(Rect, Color)], bounds: Rect) -> Option<f64> {
    (fills.iter())
        .find(|(painted, _)| *painted == bounds)
        .map(|(_, color)| color.alpha())
}

fn solid_fills(commands: &[DrawCommand]) -> Vec<(Rect, Color)> {
    (commands.iter())
        .filter_map(|command| match command {
            DrawCommand::Fill {
                shape,
                brush: Brush::Solid(color),
            } => Some((shape.bounds(), *color)),
            _ => None,
        })
        .collect()
}

#[test]
fn a_card_paints_its_tint_below_its_button_and_its_overlay_above_the_button() -> TestResult {
    let styles = StateStyles::new(overlay_while_hovered_within);
    let (mut view, mut scene) = shown(pressable_card(styles))?;
    hover_button(&mut view, &mut scene, 0)?;
    let (card, button) = (view.tagged_bounds(&"card")?, view.tagged_bounds(&"button")?);
    let layers = Layers::painted(&scene)?;
    assert_eq!(
        layers.below_label(),
        [fill(card, TINT), fill(button, BUTTON)]
    );
    assert_eq!(layers.above_label(), [fill(card, OVERLAY)]);
    Ok(())
}

#[test]
fn a_transparent_overlay_paints_nothing_before_and_after_a_hover() -> TestResult {
    let (mut with_overlay, mut scene) = shown(pressable_card(
        StateStyles::new(transparent_overlay_at_rest).motion(linear()),
    ))?;
    let (mut without_overlay, mut expected) =
        shown(pressable_card(StateStyles::new(tint_only).motion(linear())))?;
    assert_eq!(scene.commands(), expected.commands());
    for (view, scene) in [
        (&mut with_overlay, &mut scene),
        (&mut without_overlay, &mut expected),
    ] {
        hover_button(view, scene, 0)?;
        show_frame(scene, view, WINDOW_SIZE, 1000)?;
        view.input(InputEvent::Move(OUTSIDE));
        show_frame(scene, view, WINDOW_SIZE, 1000)?;
        show_frame(scene, view, WINDOW_SIZE, 2000)?;
    }
    assert_eq!(scene.commands(), expected.commands());
    Ok(())
}

#[test]
fn the_overlay_fades_in_and_out_in_step_with_a_tint_of_the_same_color() -> TestResult {
    let styles = StateStyles::new(|state: InteractionState| {
        let appearance = InteractionAppearance::default();
        if state.pointer.is_hovered_within() {
            appearance.tint(OVERLAY, CORNERS).overlay(OVERLAY, CORNERS)
        } else {
            appearance
        }
    })
    .motion(linear());
    let (mut view, mut scene) = shown(pressable_card(styles))?;
    let card = view.tagged_bounds(&"card")?;
    hover_button(&mut view, &mut scene, 0)?;
    let mut alphas = Vec::new();
    for (time_ms, pointer) in [
        (250, None),
        (500, None),
        (1000, None),
        (1000, Some(OUTSIDE)),
        (1250, None),
        (1500, None),
        (1750, None),
    ] {
        if let Some(at) = pointer {
            view.input(InputEvent::Move(at));
        }
        show_frame(&mut scene, &mut view, WINDOW_SIZE, time_ms)?;
        let layers = Layers::painted(&scene)?;
        let (tint, overlay) = (layers.alpha_below(card)?, layers.alpha_above(card)?);
        assert_f64_eq(overlay, tint);
        alphas.push(overlay);
    }
    let (rising, falling) = alphas.split_at(3);
    assert!(rising.is_sorted() && falling.is_sorted_by(|a, b| a >= b));
    assert_f64_eq(rising[1], OVERLAY.alpha() / 2.0);
    assert_f64_eq(rising[2], OVERLAY.alpha());
    show_frame(&mut scene, &mut view, WINDOW_SIZE, 2000)?;
    let button = view.tagged_bounds(&"button")?;
    let layers = Layers::painted(&scene)?;
    assert_eq!(layers.below_label(), [fill(button, BUTTON)]);
    assert_eq!(layers.above_label(), []);
    Ok(())
}

#[test]
fn a_card_without_input_handlers_paints_its_own_overlay_while_its_button_is_hovered() -> TestResult
{
    let styles = StateStyles::new(overlay_while_hovered_within);
    let (mut view, mut scene) = shown(move |ui| ui.layout(Axis::Vertical, card(&styles), button))?;
    assert_eq!(Layers::painted(&scene)?.above_label(), []);
    hover_button(&mut view, &mut scene, 0)?;
    let card = view.tagged_bounds(&"card")?;
    assert_eq!(
        Layers::painted(&scene)?.above_label(),
        [fill(card, OVERLAY)]
    );
    Ok(())
}

#[test]
fn inherited_styles_paint_no_overlay_on_a_container_without_input_handlers() -> TestResult {
    let style = InteractionStyle {
        states: Some(StateStyles::new(overlay_while_hovered_within)),
        ..InteractionStyle::default()
    };
    let (mut view, mut scene) = shown(move |ui| {
        ui.provide(&INTERACTION_STYLE, style.clone(), |ui| {
            let container = Modifier::new().tag("card").size(200.dp(), 100.dp());
            ui.layout(Axis::Vertical, container, button);
        });
    })?;
    hover_button(&mut view, &mut scene, 0)?;
    let button = view.tagged_bounds(&"button")?;
    assert_eq!(
        Layers::painted(&scene)?.above_label(),
        [fill(button, OVERLAY)]
    );
    Ok(())
}

#[test]
fn a_retained_card_paints_again_once_its_button_is_hovered_and_keeps_its_overlay() -> TestResult {
    let styles = StateStyles::new(overlay_while_hovered_within);
    let (mut view, mut scene) = shown(move |ui| {
        let card = card(&styles).on_activate(|_| {});
        ui.scoped("card", card, button);
    })?;
    show_frame(&mut scene, &mut view, WINDOW_SIZE, 0)?;
    let before = view.stats();
    hover_button(&mut view, &mut scene, 0)?;
    let hovered = view.stats();
    assert_eq!(hovered.painted_components, before.painted_components + 1);
    let card = view.tagged_bounds(&"card")?;
    assert_eq!(
        Layers::painted(&scene)?.above_label(),
        [fill(card, OVERLAY)]
    );
    let within_button = view.tagged_center(&"button")?.offset(5.dp(), Dp::ZERO);
    view.input(InputEvent::Move(within_button));
    show_frame(&mut scene, &mut view, WINDOW_SIZE, 0)?;
    assert_eq!(
        view.stats().reused_components,
        hovered.reused_components + 1
    );
    assert_eq!(
        Layers::painted(&scene)?.above_label(),
        [fill(card, OVERLAY)]
    );
    view.input(InputEvent::Move(OUTSIDE));
    show_frame(&mut scene, &mut view, WINDOW_SIZE, 0)?;
    assert_eq!(Layers::painted(&scene)?.above_label(), []);
    Ok(())
}

#[test]
fn a_card_paints_its_overlay_while_the_button_of_a_retained_component_inside_is_hovered()
-> TestResult {
    let styles = StateStyles::new(overlay_while_hovered_within);
    let (mut view, mut scene) = shown(move |ui| {
        let card = card(&styles).on_activate(|_| {});
        ui.layout(Axis::Vertical, card, |ui| {
            ui.scoped("button", Modifier::new(), button);
        });
    })?;
    hover_button(&mut view, &mut scene, 0)?;
    let card = view.tagged_bounds(&"card")?;
    assert_eq!(
        Layers::painted(&scene)?.above_label(),
        [fill(card, OVERLAY)]
    );
    Ok(())
}

#[test]
fn the_focus_ring_of_a_card_paints_above_its_overlay() -> TestResult {
    const RING: Color = Color::WHITE;
    let style = InteractionStyle {
        focus: Some(BorderStyle {
            brush: RING.into(),
            width: crate::constant!(NonNegativeDp::try_new(Dp::new(3.0))),
            radius: CORNERS,
        }),
        ..InteractionStyle::default()
    };
    let styles = StateStyles::new(|_: InteractionState| {
        InteractionAppearance::default().overlay(OVERLAY, CORNERS)
    });
    let mut compose_card = pressable_card(styles);
    let (mut view, mut scene) = shown(move |ui| {
        ui.provide(&INTERACTION_STYLE, style.clone(), &mut compose_card);
    })?;
    view.input(TAB);
    show_frame(&mut scene, &mut view, WINDOW_SIZE, 0)?;
    assert!(view.tagged_state(&"card")?.focus.visible);
    let card = view.tagged_bounds(&"card")?;
    let commands = scene.commands();
    let overlay = (commands.iter()).position(|command| {
        matches!(command, DrawCommand::Fill { shape, brush: Brush::Solid(color) }
            if shape.bounds() == card && *color == OVERLAY)
    });
    let ring = (commands.iter()).position(|command| {
        matches!(command, DrawCommand::Stroke { shape, stroke }
            if shape.bounds() == card && stroke.brush == Brush::Solid(RING))
    });
    let (overlay, ring) = (
        overlay.required("the overlay")?,
        ring.required("the focus ring")?,
    );
    assert!(overlay < ring);
    Ok(())
}

fn two_buttons(ui: &mut Ui) {
    ui.layout(Axis::Horizontal, Modifier::new().gap(40.dp()), |ui| {
        for tag in ["button a", "button b"] {
            ui.spacer(
                40.dp(),
                40.dp(),
                Modifier::new().tag(tag).on_activate(|_| {}),
            );
        }
    });
}

#[test]
fn the_overlay_of_a_card_without_input_handlers_keeps_fading_in_across_its_padding_and_buttons()
-> TestResult {
    let styles = StateStyles::new(|state: InteractionState| {
        let overlay = InteractionAppearance::default();
        if state.pointer.is_hovered_within() {
            overlay.overlay(OVERLAY, CORNERS)
        } else {
            overlay.overlay(OVERLAY.with_alpha(0.0), CORNERS)
        }
    })
    .motion(linear());
    let (mut view, mut scene) =
        shown(move |ui| ui.layout(Axis::Vertical, card(&styles), two_buttons))?;
    let (card, a, b) = (
        view.tagged_bounds(&"card")?,
        view.tagged_bounds(&"button a")?,
        view.tagged_bounds(&"button b")?,
    );
    let padding = Point::new((a.x + a.width + b.x) / 2.0, a.y + a.height / 2.0);
    let (a, b) = (a.center(), b.center());
    view.input(InputEvent::Move(a));
    show_frame(&mut scene, &mut view, WINDOW_SIZE, 0)?;
    assert_eq!(alpha_of(&solid_fills(&scene.commands()), card), None);
    let mut alphas = Vec::new();
    for (time_ms, at) in [
        (250, padding),
        (500, b),
        (750, a),
        (1000, a),
        (1500, padding),
        (2000, b),
    ] {
        view.input(InputEvent::Move(at));
        show_frame(&mut scene, &mut view, WINDOW_SIZE, time_ms)?;
        alphas.push(alpha_of(&solid_fills(&scene.commands()), card).required("the overlay")?);
    }
    let (rising, settled) = alphas.split_at(3);
    assert!(rising.is_sorted_by(|a, b| a < b));
    assert_f64_eq(rising[1], OVERLAY.alpha() / 2.0);
    assert!(rising[2] < OVERLAY.alpha());
    for alpha in settled {
        assert_f64_eq(*alpha, OVERLAY.alpha());
    }
    Ok(())
}
