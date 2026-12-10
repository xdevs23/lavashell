// SPDX-License-Identifier: GPL-3.0-only
use super::*;
use crate::accessibility::{AccessibilityAction, AccessibleValue, ActionKind, RangeInfo, Role};
use crate::float_asserts::assert_f64_eq;
use crate::geometry::Point;

#[test]
fn semantic_only_state_wakes_and_publishes_without_visual_work() -> TestResult {
    let progress = crate::reactive::State::new(1.0);
    let read = progress.clone();
    let mut scene = Scene::default();
    let mut view = View::new(crate::platform::fixture::facts(), move |ui| {
        let read = read.clone();
        ui.spacer(
            100.dp(),
            20.dp(),
            Modifier::new()
                .semantics(Semantics {
                    role: Some(Role::ProgressIndicator),
                    name: Some(String::from("Existing progress copy")),
                    ..Default::default()
                })
                .semantics_dynamic(move |semantics| {
                    semantics.value = Some(AccessibleValue::Number(read.get()));
                }),
        );
    });
    frame(&mut scene, &mut view)?;
    let node = target(&view, "Existing progress copy")?;
    assert!(!view.needs_frame());
    let compositions = view.stats().root_compositions;
    progress.set(2.0);
    assert!(view.needs_frame());
    assert!(view.needs_accessibility_update());
    assert!(!view.needs_visual_frame());
    view.update_accessibility();
    let update = view.accessibility();
    assert_eq!(
        update.nodes[&node].value,
        Some(AccessibleValue::Number(2.0))
    );
    assert_eq!(view.stats().root_compositions, compositions);
    assert!(!view.needs_accessibility_update());
    assert!(!view.needs_frame());
    Ok(())
}

#[test]
fn removed_dynamic_provider_expires_its_reactive_dependency() -> TestResult {
    let visible = crate::reactive::State::new(true);
    let progress = crate::reactive::State::new(1.0);
    let show = visible.clone();
    let read = progress.clone();
    let mut scene = Scene::default();
    let mut view = View::new(crate::platform::fixture::facts(), move |ui| {
        if show.get() {
            let read = read.clone();
            ui.text(
                "Existing text",
                Modifier::new().semantics_dynamic(move |semantics| {
                    semantics.value = Some(AccessibleValue::Number(read.get()));
                }),
            );
        }
    });
    frame(&mut scene, &mut view)?;
    visible.set(false);
    frame(&mut scene, &mut view)?;
    progress.set(2.0);
    assert!(!view.needs_accessibility_update());
    assert!(!view.needs_frame());
    Ok(())
}

#[test]
fn metadata_updates_preserve_visual_dirtiness_and_dynamic_actions_use_latest_value() -> TestResult {
    let value = crate::reactive::State::new(1.0);
    let read = value.clone();
    let mut scene = Scene::default();
    let mut view = View::new(crate::platform::fixture::facts(), move |ui| {
        let read = read.clone();
        let write = read.clone();
        ui.spacer(
            100.dp(),
            20.dp(),
            Modifier::new()
                .semantics(Semantics {
                    role: Some(Role::Slider),
                    name: Some(String::from("Existing slider copy")),
                    range: Some(RangeInfo {
                        min: 0.0,
                        max: 10.0,
                        step: Some(1.0),
                    }),
                    ..Default::default()
                })
                .semantics_dynamic(move |semantics| {
                    semantics.value = Some(AccessibleValue::Number(read.get()));
                })
                .on_accessibility_action(ActionKind::SetValue, move |action| {
                    if let AccessibilityAction::SetValue(AccessibleValue::Number(value)) = action {
                        write.set(value);
                    }
                    Ok(())
                }),
        );
    });
    frame(&mut scene, &mut view)?;
    let node = target(&view, "Existing slider copy")?;
    value.set(5.0);
    assert_eq!(
        request(&mut view, node, AccessibilityAction::Increment),
        PERFORMED
    );
    assert_f64_eq(value.get(), 6.0);
    assert_eq!(
        request(&mut view, node, AccessibilityAction::Increment),
        PERFORMED
    );
    assert_f64_eq(value.get(), 7.0);
    assert!(view.needs_visual_frame());
    view.update_accessibility();
    assert!(
        view.needs_visual_frame(),
        "semantic publication must not clear input-triggered redraw"
    );
    assert_eq!(
        view.accessibility.tree.nodes[&node].value,
        Some(AccessibleValue::Number(7.0))
    );
    Ok(())
}

#[test]
fn dynamic_disabled_metadata_gates_real_input_and_reenables_without_composition() -> TestResult {
    let disabled = crate::reactive::State::new(false);
    let state = disabled.clone();
    let activations = crate::reactive::State::new(0);
    let activated = activations.clone();
    let mut scene = Scene::default();
    let mut view = View::new(crate::platform::fixture::facts(), move |ui| {
        let state = state.clone();
        let activated = activated.clone();
        ui.text(
            "Existing action copy",
            Modifier::new()
                .on_activate(move |_| activated.set(activated.get() + 1))
                .semantics_dynamic(move |semantics| semantics.state.disabled = state.get()),
        );
    });
    frame(&mut scene, &mut view)?;
    let node = target(&view, "Existing action copy")?;
    assert_eq!(
        request(&mut view, node, AccessibilityAction::Focus),
        PERFORMED
    );
    frame(&mut scene, &mut view)?;
    let compositions = view.stats().root_compositions;
    let point = Point::new(1.dp(), 1.dp());
    disabled.set(true);
    view.update_accessibility();
    press_and_release_at(&mut view, point);
    view.input(InputEvent::Key {
        key: Key::Enter,
        shift: false,
    });
    assert_eq!(activations.get(), 0);
    disabled.set(false);
    view.update_accessibility();
    press_and_release_at(&mut view, point);
    assert_eq!(activations.get(), 1);
    assert_eq!(view.stats().root_compositions, compositions);
    Ok(())
}

#[test]
fn inactive_accessibility_skips_builds_until_activated_and_deactivates_cleanly() -> TestResult {
    let progress = crate::reactive::State::new(1.0);
    let read = progress.clone();
    let disabled = crate::reactive::State::new(false);
    let is_disabled = disabled.clone();
    let activations = crate::reactive::State::new(0);
    let activated = activations.clone();
    let mut scene = Scene::default();
    let mut view = View::new(crate::platform::fixture::facts(), move |ui| {
        let read = read.clone();
        let is_disabled = is_disabled.clone();
        let activated = activated.clone();
        ui.scoped("card", Modifier::new(), move |ui| {
            let read = read.clone();
            let is_disabled = is_disabled.clone();
            let activated = activated.clone();
            ui.text(
                "Toggle me",
                Modifier::new()
                    .on_activate(move |_activation| activated.set(activated.get() + 1))
                    .semantics_dynamic(move |semantics| {
                        semantics.value = Some(AccessibleValue::Number(read.get()));
                        semantics.state.disabled = is_disabled.get();
                    }),
            );
        });
    });
    view.set_accessibility_active(false);
    frame(&mut scene, &mut view)?;
    assert_eq!(view.stats().accessibility_builds, 0);
    assert!(view.accessibility().nodes.is_empty());

    progress.set(2.0);
    assert!(view.needs_accessibility_update());
    view.update_accessibility();
    assert_eq!(view.stats().accessibility_builds, 0);
    assert!(view.accessibility().nodes.is_empty());
    assert!(!view.needs_accessibility_update());

    disabled.set(true);
    assert!(view.needs_accessibility_update());
    press_and_release_at(&mut view, Point::new(1.dp(), 1.dp()));
    assert_eq!(view.stats().accessibility_builds, 0);
    assert_eq!(activations.get(), 0);

    disabled.set(false);
    view.set_accessibility_active(true);
    assert!(view.needs_visual_frame());
    frame(&mut scene, &mut view)?;
    assert_eq!(view.stats().accessibility_builds, 1);
    let node = target(&view, "Toggle me")?;
    assert_eq!(
        view.accessibility().nodes[&node].value,
        Some(AccessibleValue::Number(2.0))
    );
    assert!(view.accessibility().nodes[&node].bounds.width > 0.dp());

    view.set_accessibility_active(false);
    assert!(view.accessibility().nodes.is_empty());
    view.invalidate();
    frame(&mut scene, &mut view)?;
    assert_eq!(view.stats().accessibility_builds, 1);
    assert!(view.accessibility().nodes.is_empty());
    Ok(())
}
