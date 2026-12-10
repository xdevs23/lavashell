// SPDX-License-Identifier: GPL-3.0-only
use super::*;
use crate::animation::Animation;
use crate::geometry::{Axis, Color, Viewport};
use crate::scene::{Affine, Brush, DrawCommand};
use crate::scroll::ScrollState;
use crate::units::{Radians, RadiansExt, SpExt};

fn paint_viewport() -> Viewport {
    Viewport::new(Size::new(200.dp(), 200.dp()), Density::ONE)
}

fn fill_colors(scene: &Scene) -> Vec<Color> {
    (scene.commands().into_iter())
        .filter_map(|command| match command {
            DrawCommand::Fill {
                brush: Brush::Solid(color),
                ..
            } => Some(color),
            _ => None,
        })
        .collect()
}

fn text_colors(scene: &Scene) -> Vec<Color> {
    (scene.commands().into_iter())
        .filter_map(|command| match command {
            DrawCommand::Text { style, .. } => Some(style.color),
            _ => None,
        })
        .collect()
}

fn group_transforms(scene: &Scene) -> Vec<Affine> {
    scene.groups().iter().map(|group| group.transform).collect()
}

fn command_opacities(scene: &Scene) -> Vec<f64> {
    (scene.commands().into_iter())
        .filter_map(|command| match command {
            DrawCommand::Opacity(alpha) => Some(alpha),
            _ => None,
        })
        .collect()
}

#[test]
fn scoped_rotation_change_repaints_without_running_layout() -> TestResult {
    let angle = State::new(Radians::ZERO);
    let read = angle.clone();
    let mut scene = Scene::default();
    let mut view = View::new(crate::platform::fixture::facts(), move |ui| {
        let read = read.clone();
        ui.scoped("spinner", Modifier::new(), move |ui| {
            ui.spacer(
                40.dp(),
                20.dp(),
                Modifier::new()
                    .rotation(read.get())
                    .background(Color::WHITE)
                    .tag("bar"),
            );
        });
    });
    advance_with(&mut scene, &mut view, paint_viewport(), &mut Metrics)?;
    let before = view.stats();
    assert_eq!(
        group_transforms(&scene),
        [Affine::IDENTITY, Affine::IDENTITY]
    );

    angle.set(90.deg());
    advance_with(&mut scene, &mut view, paint_viewport(), &mut Metrics)?;
    assert_eq!(view.stats().layouts, before.layouts);
    assert_eq!(
        view.stats().component_compositions,
        before.component_compositions + 1
    );
    assert_eq!(
        view.stats().painted_components,
        before.painted_components + 1
    );
    let expected = Affine::rotate_about(Point::new(20.dp(), 10.dp()), 90.deg());
    assert_eq!(group_transforms(&scene), [Affine::IDENTITY, expected]);
    Ok(())
}

#[test]
fn scoped_background_color_and_opacity_changes_repaint_without_layout() -> TestResult {
    let dark = Color::rgb(0x0011_1111);
    let background = State::new(Color::WHITE);
    let ink = State::new(dark);
    let opacity = State::new(1.0_f64);
    let (bg_read, ink_read, opacity_read) = (background.clone(), ink.clone(), opacity.clone());
    let red = Color::rgb(0x00CC_2233);
    let blue = Color::rgb(0x0022_44CC);
    let mut scene = Scene::default();
    let mut view = View::new(crate::platform::fixture::facts(), move |ui| {
        let (bg_read, ink_read, opacity_read) =
            (bg_read.clone(), ink_read.clone(), opacity_read.clone());
        ui.scoped("card", Modifier::new(), move |ui| {
            ui.layout(
                Axis::Vertical,
                Modifier::new()
                    .background(bg_read.get())
                    .opacity(opacity_read.get()),
                |ui| {
                    ui.text("hello", Modifier::new().color(ink_read.get()));
                },
            );
        });
    });
    advance_with(&mut scene, &mut view, paint_viewport(), &mut Metrics)?;
    let before = view.stats();
    assert_eq!(fill_colors(&scene), [Color::WHITE]);
    assert_eq!(text_colors(&scene), [dark]);

    background.set(red);
    ink.set(blue);
    opacity.set(0.4);
    advance_with(&mut scene, &mut view, paint_viewport(), &mut Metrics)?;
    assert_eq!(view.stats().layouts, before.layouts);
    assert_eq!(
        view.stats().component_compositions,
        before.component_compositions + 1
    );
    assert_eq!(fill_colors(&scene), [red]);
    assert_eq!(text_colors(&scene), [blue]);
    assert_eq!(command_opacities(&scene), [0.4]);
    Ok(())
}

#[test]
fn empty_scoped_driver_recompose_skips_layout_and_keeps_outer_painting() -> TestResult {
    let offset = State::new(0.dp());
    let scroll = ScrollState::new(Axis::Vertical);
    let (read, driven, list_scroll) = (offset.clone(), scroll.clone(), scroll.clone());
    let mut scene = Scene::default();
    let mut view = View::new(crate::platform::fixture::facts(), move |ui| {
        let (read, driven, list_scroll) = (read.clone(), driven.clone(), list_scroll.clone());
        ui.scoped("page", Modifier::new(), move |ui| {
            let (read, driven) = (read.clone(), driven.clone());
            ui.scroll(
                list_scroll.clone(),
                Modifier::new().size(100.dp(), 100.dp()),
                |ui| {
                    ui.spacer(100.dp(), 400.dp(), Modifier::new().background(Color::WHITE));
                },
            );
            ui.scoped("scroll-driver", Modifier::new(), move |_| {
                driven.jump_to(read.get());
            });
        });
    });
    advance_with(&mut scene, &mut view, paint_viewport(), &mut Metrics)?;
    let before = view.stats();

    offset.set(75.dp());
    advance_with(&mut scene, &mut view, paint_viewport(), &mut Metrics)?;
    assert_eq!(view.stats().layouts, before.layouts);
    assert_eq!(
        view.stats().component_compositions,
        before.component_compositions + 1
    );
    assert_eq!(view.stats().painted_components, before.painted_components);
    assert_eq!(scroll.offset(), 75.dp());
    let scrolled = Affine::translate(Point::new(0.dp(), (-75.0).dp()));
    assert!(
        group_transforms(&scene).contains(&scrolled),
        "{:?}",
        group_transforms(&scene)
    );
    Ok(())
}

#[test]
fn scoped_padding_width_and_added_modifier_still_trigger_layout() -> TestResult {
    let pad = State::new(0.dp());
    let width = State::new(40.dp());
    let rotated = State::new(false);
    let (pad_read, width_read, rotated_read) = (pad.clone(), width.clone(), rotated.clone());
    let mut scene = Scene::default();
    let mut view = View::new(crate::platform::fixture::facts(), move |ui| {
        let (pad_read, width_read, rotated_read) =
            (pad_read.clone(), width_read.clone(), rotated_read.clone());
        ui.scoped("box", Modifier::new(), move |ui| {
            let mut modifier = Modifier::new()
                .padding(pad_read.get())
                .width(width_read.get())
                .tag("box");
            if rotated_read.get() {
                modifier = modifier.rotation(90.deg());
            }
            ui.spacer(10.dp(), 20.dp(), modifier.background(Color::WHITE));
        });
    });
    advance_with(&mut scene, &mut view, paint_viewport(), &mut Metrics)?;

    let before_pad = view.stats();
    pad.set(10.dp());
    advance_with(&mut scene, &mut view, paint_viewport(), &mut Metrics)?;
    assert_eq!(view.stats().layouts, before_pad.layouts + 1);
    assert_eq!(
        view.tagged_bounds(&"box")?,
        Rect::new(0.dp(), 0.dp(), 60.dp(), 40.dp())
    );

    let before_width = view.stats();
    width.set(80.dp());
    advance_with(&mut scene, &mut view, paint_viewport(), &mut Metrics)?;
    assert_eq!(view.stats().layouts, before_width.layouts + 1);
    assert_eq!(
        view.tagged_bounds(&"box")?,
        Rect::new(0.dp(), 0.dp(), 100.dp(), 40.dp())
    );

    let before_rotation = view.stats();
    rotated.set(true);
    advance_with(&mut scene, &mut view, paint_viewport(), &mut Metrics)?;
    assert_eq!(view.stats().layouts, before_rotation.layouts + 1);
    Ok(())
}

#[test]
fn scoped_text_font_size_and_child_changes_still_trigger_layout() -> TestResult {
    let label = State::new(String::from("hi"));
    let font_size = State::new(14.sp());
    let extra = State::new(false);
    let (label_read, size_read, extra_read) = (label.clone(), font_size.clone(), extra.clone());
    let mut scene = Scene::default();
    let mut view = View::new(crate::platform::fixture::facts(), move |ui| {
        let (label_read, size_read, extra_read) =
            (label_read.clone(), size_read.clone(), extra_read.clone());
        ui.scoped("list", Modifier::new(), move |ui| {
            ui.layout(Axis::Vertical, Modifier::new().tag("list"), |ui| {
                ui.text(
                    label_read.get(),
                    Modifier::new().font_size(size_read.get()).tag("label"),
                );
                if extra_read.get() {
                    ui.spacer(20.dp(), 30.dp(), Modifier::new().tag("extra"));
                }
            });
        });
    });
    advance_with(&mut scene, &mut view, paint_viewport(), &mut Metrics)?;
    let initial_label = view.tagged_bounds(&"label")?;

    let before_text = view.stats();
    label.set(String::from("longer text"));
    advance_with(&mut scene, &mut view, paint_viewport(), &mut Metrics)?;
    assert_eq!(view.stats().layouts, before_text.layouts + 1);
    assert!(view.tagged_bounds(&"label")?.width > initial_label.width);

    let before_font = view.stats();
    font_size.set(24.sp());
    advance_with(&mut scene, &mut view, paint_viewport(), &mut Metrics)?;
    assert_eq!(view.stats().layouts, before_font.layouts + 1);

    let before_add = view.stats();
    extra.set(true);
    advance_with(&mut scene, &mut view, paint_viewport(), &mut Metrics)?;
    assert_eq!(view.stats().layouts, before_add.layouts + 1);
    assert!(view.bounds_of(&"extra").is_some());

    let before_remove = view.stats();
    extra.set(false);
    advance_with(&mut scene, &mut view, paint_viewport(), &mut Metrics)?;
    assert_eq!(view.stats().layouts, before_remove.layouts + 1);
    assert!(view.bounds_of(&"extra").is_none());
    Ok(())
}

#[test]
fn nested_component_with_layout_read_re_subscribes_after_outer_paint_recompose() -> TestResult {
    let tint = State::new(Color::WHITE);
    let shift = Animation::new(0.dp())?;
    let (tint_read, shift_read) = (tint.clone(), shift.clone());
    let mut scene = Scene::default();
    let mut view = View::new(crate::platform::fixture::facts(), move |ui| {
        let (tint_read, shift_read) = (tint_read.clone(), shift_read.clone());
        ui.scoped("outer", Modifier::new(), move |ui| {
            let shift_read = shift_read.clone();
            ui.layout(
                Axis::Vertical,
                Modifier::new().background(tint_read.get()),
                |ui| {
                    ui.scoped("inner", Modifier::new(), move |ui| {
                        ui.spacer(
                            20.dp(),
                            20.dp(),
                            Modifier::new().offset(&shift_read, 0.dp()).tag("moved"),
                        );
                    });
                },
            );
        });
    });
    advance_with(&mut scene, &mut view, paint_viewport(), &mut Metrics)?;

    let before_tint = view.stats();
    tint.set(Color::rgb(0x0011_1111));
    advance_with(&mut scene, &mut view, paint_viewport(), &mut Metrics)?;
    assert_eq!(view.stats().layouts, before_tint.layouts + 1);

    shift.snap(25.dp())?;
    assert!(view.needs_frame());
    advance_with(&mut scene, &mut view, paint_viewport(), &mut Metrics)?;
    assert_eq!(
        view.tagged_bounds(&"moved")?,
        Rect::new(25.dp(), 0.dp(), 20.dp(), 20.dp())
    );
    Ok(())
}

#[test]
fn mixed_paint_only_and_layout_changed_components_in_one_frame_run_layout() -> TestResult {
    let angle = State::new(Radians::ZERO);
    let width = State::new(30.dp());
    let (angle_read, width_read) = (angle.clone(), width.clone());
    let mut scene = Scene::default();
    let mut view = View::new(crate::platform::fixture::facts(), move |ui| {
        let (angle_read, width_read) = (angle_read.clone(), width_read.clone());
        ui.layout(Axis::Vertical, Modifier::new(), |ui| {
            ui.scoped("paint-only", Modifier::new(), move |ui| {
                ui.spacer(
                    20.dp(),
                    20.dp(),
                    Modifier::new()
                        .rotation(angle_read.get())
                        .background(Color::WHITE),
                );
            });
            ui.scoped("resized", Modifier::new(), move |ui| {
                ui.spacer(
                    10.dp(),
                    20.dp(),
                    Modifier::new().width(width_read.get()).tag("resized"),
                );
            });
        });
    });
    advance_with(&mut scene, &mut view, paint_viewport(), &mut Metrics)?;
    let before = view.stats();

    angle.set(90.deg());
    width.set(70.dp());
    advance_with(&mut scene, &mut view, paint_viewport(), &mut Metrics)?;
    assert_eq!(view.stats().layouts, before.layouts + 1);
    assert_eq!(
        view.tagged_bounds(&"resized")?,
        Rect::new(0.dp(), 20.dp(), 70.dp(), 20.dp())
    );
    let expected_rotation = Affine::rotate_about(Point::new(10.dp(), 10.dp()), 90.deg());
    assert!(group_transforms(&scene).contains(&expected_rotation));
    Ok(())
}

#[test]
fn nested_component_reading_paint_state_re_subscribes_without_layout() -> TestResult {
    let tint = State::new(Color::WHITE);
    let ink = State::new(Color::rgb(0x0011_2233));
    let (tint_read, ink_read) = (tint.clone(), ink.clone());
    let first_tint = Color::rgb(0x0044_5566);
    let updated_ink = Color::rgb(0x00AA_BBCC);
    let mut scene = Scene::default();
    let mut view = View::new(crate::platform::fixture::facts(), move |ui| {
        let (tint_read, ink_read) = (tint_read.clone(), ink_read.clone());
        ui.scoped("outer", Modifier::new(), move |ui| {
            let ink_read = ink_read.clone();
            ui.layout(
                Axis::Vertical,
                Modifier::new().background(tint_read.get()),
                |ui| {
                    let ink_read = ink_read.clone();
                    ui.scoped("inner", Modifier::new(), move |ui| {
                        let ink_read = ink_read.clone();
                        let square = Rect::new(0.dp(), 0.dp(), 10.dp(), 10.dp());
                        ui.canvas(square.size(), Modifier::new(), move |d| {
                            d.fill(square, ink_read.get());
                        });
                    });
                },
            );
        });
    });
    advance_with(&mut scene, &mut view, paint_viewport(), &mut Metrics)?;

    let before_outer = view.stats();
    tint.set(first_tint);
    advance_with(&mut scene, &mut view, paint_viewport(), &mut Metrics)?;
    assert_eq!(view.stats().layouts, before_outer.layouts);

    let before_inner = view.stats();
    ink.set(updated_ink);
    assert!(view.needs_frame());
    advance_with(&mut scene, &mut view, paint_viewport(), &mut Metrics)?;
    assert_eq!(view.stats().layouts, before_inner.layouts);
    assert_eq!(fill_colors(&scene), [first_tint, updated_ink]);
    Ok(())
}

#[test]
fn scoped_border_and_semantics_changes_update_without_running_layout() -> TestResult {
    let border_width = State::new(1.dp());
    let border_color = State::new(Color::WHITE);
    let label = State::new(String::from("before"));
    let (width_read, color_read, label_read) =
        (border_width.clone(), border_color.clone(), label.clone());
    let red = Color::rgb(0x00DD_2222);
    let mut scene = Scene::default();
    let mut view = View::new(crate::platform::fixture::facts(), move |ui| {
        let (width_read, color_read, label_read) =
            (width_read.clone(), color_read.clone(), label_read.clone());
        ui.scoped("badged", Modifier::new(), move |ui| {
            let text = label_read.get();
            ui.spacer(
                40.dp(),
                20.dp(),
                Modifier::new()
                    .border(color_read.get(), width_read.get(), 4.dp())
                    .semantics_with(move |semantics| {
                        semantics.role = Some(crate::accessibility::Role::Button);
                        semantics.name = Some(text.clone());
                    }),
            );
        });
    });
    advance_with(&mut scene, &mut view, paint_viewport(), &mut Metrics)?;
    let before = view.stats();

    border_width.set(3.dp());
    border_color.set(red);
    label.set(String::from("after"));
    advance_with(&mut scene, &mut view, paint_viewport(), &mut Metrics)?;
    assert_eq!(view.stats().layouts, before.layouts);
    let strokes: Vec<_> = (scene.commands().into_iter())
        .filter_map(|command| match command {
            DrawCommand::Stroke { stroke, .. } => Some((stroke.brush, stroke.width.get())),
            _ => None,
        })
        .collect();
    assert_eq!(strokes, [(Brush::from(red), 3.dp())]);
    let names: Vec<_> = (view.accessibility().nodes.values())
        .filter_map(|node| node.name.as_deref())
        .collect();
    assert_eq!(names, ["after"]);
    Ok(())
}
