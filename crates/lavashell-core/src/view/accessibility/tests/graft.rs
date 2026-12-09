// SPDX-License-Identifier: GPL-3.0-only
use super::*;
use crate::units::Positive;
use crate::view::GraftInbox;
use std::rc::Rc;

#[test]
fn graft_nodes_remain_exported_under_merged_semantics_and_report_scale() -> TestResult {
    let mut scene = Scene::default();
    let namespace = scene.create_namespace()?;
    let scale = Positive::try_new(1.5).ok().required("a positive scale")?;
    let inbox = Rc::new(GraftInbox::default());
    let mut view = View::new(crate::platform::fixture::facts(), move |ui| {
        let input = Rc::clone(&inbox);
        ui.layout(
            Axis::Vertical,
            Modifier::new()
                .semantics_with(|semantics| semantics.mode = SemanticsMode::MergeDescendants)
                .visual_scale(scale),
            |ui| {
                ui.graft(
                    namespace,
                    Size::new(80.dp(), 40.dp()),
                    input,
                    Modifier::new(),
                );
            },
        );
    });
    frame(&mut scene, &mut view)?;

    let grafts = view.graft_nodes();
    assert_eq!(grafts.len(), 1);
    let (&node_id, &graft) = grafts.iter().next().required("a graft node")?;
    assert_eq!(graft.namespace, namespace);
    assert!((graft.scale_x - 1.5).abs() < 1e-6);
    assert!((graft.scale_y - 1.5).abs() < 1e-6);
    assert!(view.accessibility().nodes.contains_key(&node_id));
    Ok(())
}

#[test]
fn focus_graft_and_reveal_graft_focus_and_scroll_a_graft_into_view() -> TestResult {
    let mut scene = Scene::default();
    let namespace = scene.create_namespace()?;
    let inbox = Rc::new(GraftInbox::default());
    let mut view = View::new(crate::platform::fixture::facts(), move |ui| {
        let input = Rc::clone(&inbox);
        ui.scroll(
            Axis::Vertical,
            Modifier::new().size(200.dp(), 100.dp()),
            |ui| {
                ui.spacer(200.dp(), 180.dp(), Modifier::new());
                ui.graft(
                    namespace,
                    Size::new(100.dp(), 40.dp()),
                    input,
                    Modifier::new(),
                );
            },
        );
    });
    frame(&mut scene, &mut view)?;

    let graft_id = *view.graft_nodes().keys().next().required("a graft node")?;
    assert_eq!(view.focused_graft(), None);
    assert_eq!(view.accessibility().nodes[&graft_id].visible_bounds, None);

    assert!(view.reveal_graft(namespace));
    frame(&mut scene, &mut view)?;
    assert!(
        view.accessibility().nodes[&graft_id]
            .visible_bounds
            .is_some()
    );

    assert!(view.focus_graft(namespace));
    assert_eq!(view.focused_graft(), Some(namespace));
    Ok(())
}
