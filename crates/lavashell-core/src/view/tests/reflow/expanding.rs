// SPDX-License-Identifier: GPL-3.0-only
use super::*;
use crate::float_asserts::assert_f64s_eq;

const ITEM_HEIGHT: Dp = Dp::new(20.0);

fn menu_view(open: &State<bool>, transition: &Transition) -> Result<(View, Scene), TestError> {
    let open = open.clone();
    let transition = *transition;
    let mut scene = Scene::default();
    let mut view = View::new(crate::platform::fixture::facts(), move |ui| {
        let menu = Modifier::new()
            .offset(20.dp(), 10.dp())
            .material(Material::new(ISLAND), 10.dp())
            .clip(10.dp())
            .transition(transition);
        let items: &[&'static str] = if open.get() {
            &["first", "second", "third"]
        } else {
            &["first"]
        };
        ui.key("menu", menu, |ui| {
            ui.layout(Axis::Vertical, Modifier::new(), |ui| {
                for item in items {
                    let modifier = Modifier::new().background(PIECE).tag(*item);
                    ui.key(*item, modifier, |ui| {
                        ui.spacer(100.dp(), ITEM_HEIGHT, Modifier::new());
                    });
                }
            });
        });
    });
    show_frame(&mut scene, &mut view, WINDOW_SIZE, 0)?;
    Ok((view, scene))
}

#[test]
fn a_menu_opening_with_a_default_transition_reveals_its_items_unstretched() -> TestResult {
    let open = State::new(false);
    let (mut view, mut scene) = menu_view(&open, &Transition::new(linear()))?;
    halfway(&mut view, &mut scene, &open, true)?;
    let live = Rect::new(20.dp(), 10.dp(), 100.dp(), 40.dp());
    assert_eq!(glass(&scene)?, live);
    let (clip_at, revealed) = clip(&scene)?;
    assert_eq!(revealed, live);
    let pieces = fills(&scene, PIECE)?;
    assert!(
        (pieces.iter()).all(|fill| inside_clip(&scene.commands(), clip_at, fill.command)),
        "every item is drawn inside the reveal clip"
    );
    let items: Vec<_> = (pieces.iter())
        .map(|fill| (fill.rect, fill.scale))
        .collect();
    let item_at = |y: f64| Rect::new(20.dp(), Dp::new(y), 100.dp(), ITEM_HEIGHT);
    assert_eq!(
        items,
        [
            (item_at(10.0), (1.0, 1.0)),
            (item_at(30.0), (1.0, 1.0)),
            (item_at(50.0), (1.0, 1.0)),
        ]
    );
    Ok(())
}

#[test]
fn a_menu_opening_with_a_scaling_transition_stretches_its_items_to_its_live_bounds() -> TestResult {
    let open = State::new(false);
    let (mut view, mut scene) = menu_view(&open, &Transition::new(linear()).scale())?;
    halfway(&mut view, &mut scene, &open, true)?;
    assert_eq!(
        glass(&scene)?,
        Rect::new(20.dp(), 10.dp(), 100.dp(), 40.dp())
    );
    let items = fills(&scene, PIECE)?;
    let live_over_laid_out = 40.0 / 60.0;
    let stretched_height = ITEM_HEIGHT.get() * live_over_laid_out;
    let tops: Vec<_> = items.iter().map(|fill| fill.rect.y.get()).collect();
    let heights: Vec<_> = items.iter().map(|fill| fill.rect.height.get()).collect();
    let scales: Vec<_> = (items.iter())
        .flat_map(|fill| [fill.scale.0, fill.scale.1])
        .collect();
    assert_f64s_eq(
        &tops,
        &[10.0, 10.0 + stretched_height, 10.0 + 2.0 * stretched_height],
    );
    assert_f64s_eq(&heights, &[stretched_height; 3]);
    assert_f64s_eq(&scales, &[1.0, live_over_laid_out].repeat(3));
    Ok(())
}
