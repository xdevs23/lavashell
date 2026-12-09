// SPDX-License-Identifier: GPL-3.0-only
use super::*;
use crate::hosted_views::{HostedViews, ProcessGuest};
use crate::surface_records::SurfaceRecords;
use lavashell_actor::{Closed, Outlet};
use lavashell_core::frame::FrameTime;
use lavashell_core::geometry::{Size, Viewport};
use lavashell_core::input_method::{TextCommand, TextSession};
use lavashell_core::preferences::PreferenceOverrides;
use lavashell_core::scene::ChangeSink;
use lavashell_core::scene::tree::{NamespaceId, NamespaceIds};
use lavashell_core::ui::Modifier;
use lavashell_core::units::Density;
use lavashell_core::view::{BubbleTicket, Cursor, GraftDelivery, GraftNode, View, frame_into};
use lavashell_platform::{AccessibilityEvent, SurfaceEvent};
use lavashell_test_fixtures::{NoText, RecordedScene, issued_surface_id};
use std::cell::Cell;
use std::rc::Rc;
use std::time::Duration;

fn graft_node(namespace: NamespaceId) -> GraftNode {
    GraftNode {
        namespace,
        scale_x: 1.0,
        scale_y: 1.0,
    }
}

fn scaled_graft_node(namespace: NamespaceId, scale: f64) -> GraftNode {
    GraftNode {
        namespace,
        scale_x: scale,
        scale_y: scale,
    }
}

fn host_with_graft(
    graft_bounds: Rect,
    graft_visible: Option<Rect>,
    graft: GraftNode,
) -> (AccessibilityTree, BTreeMap<NodeId, GraftNode>) {
    let mut host = AccessibilityTree {
        revision: 1,
        root: NodeId(0),
        focus: None,
        nodes: BTreeMap::new(),
    };
    let mut host_root = node(0, Role::Window, "Host");
    host_root.bounds = Rect::new(0.dp(), 0.dp(), 400.dp(), 300.dp());
    host_root.visible_bounds = Some(host_root.bounds);
    host_root.children = vec![NodeId(1)];
    let mut graft_box = node(1, Role::Group, "Embedded");
    graft_box.bounds = graft_bounds;
    graft_box.visible_bounds = graft_visible;
    host.nodes
        .extend([(NodeId(0), host_root), (NodeId(1), graft_box)]);
    (host, [(NodeId(1), graft)].into())
}

fn simple_guest(button_bounds: Rect, name: &str) -> AccessibilityTree {
    let mut guest = AccessibilityTree {
        revision: 1,
        root: NodeId(0),
        focus: Some(NodeId(1)),
        nodes: BTreeMap::new(),
    };
    let mut guest_root = node(0, Role::Group, "Guest Root");
    guest_root.bounds = Rect::new(0.dp(), 0.dp(), 120.dp(), 80.dp());
    guest_root.visible_bounds = Some(guest_root.bounds);
    guest_root.children = vec![NodeId(1)];
    let mut guest_button = node(1, Role::Button, name);
    guest_button.bounds = button_bounds;
    guest_button.visible_bounds = Some(button_bounds);
    guest_button.actions = [ActionKind::Activate].into();
    guest
        .nodes
        .extend([(NodeId(0), guest_root), (NodeId(1), guest_button)]);
    guest
}

fn publish_tree(
    state: &mut SurfaceAccessibility,
    composed: &GraftedAccessibility<'_>,
) -> Result<TreeUpdate, AccessibilityTestError> {
    let surface = issued_surface_id(1)?;
    let Some(AccessibilityRequest::Publish { tree: update, .. }) =
        publish_composed(state, surface, composed, Republish::WhenChanged)?
    else {
        return Err(AccessibilityTestError::NotPublished);
    };
    Ok(*update)
}

#[test]
fn a_grafted_tree_splices_under_its_host_node_with_translated_bounds_and_isolated_ids()
-> Result<(), AccessibilityTestError> {
    let mut namespaces = NamespaceIds::default();
    let namespace = namespaces.next_id()?;
    let (host, host_grafts) = host_with_graft(
        Rect::new(50.dp(), 40.dp(), 120.dp(), 80.dp()),
        Some(Rect::new(50.dp(), 40.dp(), 120.dp(), 80.dp())),
        graft_node(namespace),
    );
    let guest = simple_guest(
        Rect::new(10.dp(), 20.dp(), 150.dp(), 30.dp()),
        "Guest Click",
    );
    let composed = GraftedAccessibility {
        host: &host,
        host_grafts,
        host_focused_graft: Some(namespace),
        guests: [(
            namespace,
            GraftedTree {
                tree: guest,
                grafts: BTreeMap::new(),
                focused_graft: None,
            },
        )]
        .into(),
    };

    let mut state = SurfaceAccessibility::new(None);
    state.activate();
    let update = publish_tree(&mut state, &composed)?;

    let host_graft_id = state.ids.node(TreeOwner::Host, NodeId(1))?;
    let guest_root_id = state.ids.node(TreeOwner::Graft(namespace), NodeId(0))?;
    let guest_button_id = state.ids.node(TreeOwner::Graft(namespace), NodeId(1))?;
    assert_ne!(host_graft_id, guest_button_id);

    let nodes: BTreeMap<_, _> = update.nodes.into_iter().collect();
    assert_eq!(nodes[&host_graft_id].children(), &[guest_root_id]);
    assert_eq!(update.focus, guest_button_id);
    assert_eq!(
        nodes[&guest_button_id].bounds(),
        Some(accesskit::Rect::new(60.0, 60.0, 170.0, 90.0))
    );

    let targeted = state
        .action(request(Action::Click, guest_button_id, None), &composed)
        .ok_or(AccessibilityTestError::RefusedAction)?;
    assert_eq!(targeted.owner, TreeOwner::Graft(namespace));
    assert_eq!(targeted.request.target, NodeId(1));
    assert_eq!(targeted.request.action, AccessibilityAction::Activate);

    let surface = issued_surface_id(1)?;
    assert_eq!(
        publish_composed(&mut state, surface, &composed, Republish::WhenChanged)?,
        None
    );

    let mut updated_guests = composed.guests.clone();
    if let Some(entry) = updated_guests.get_mut(&namespace) {
        entry.tree.revision += 1;
    }
    let updated = GraftedAccessibility {
        guests: updated_guests,
        ..composed
    };
    assert!(publish_composed(&mut state, surface, &updated, Republish::WhenChanged)?.is_some());
    Ok(())
}

#[test]
fn duplicate_grafts_of_one_namespace_attach_the_guest_root_only_once()
-> Result<(), AccessibilityTestError> {
    let mut namespaces = NamespaceIds::default();
    let namespace = namespaces.next_id()?;
    let mut host = AccessibilityTree {
        revision: 1,
        root: NodeId(0),
        focus: None,
        nodes: BTreeMap::new(),
    };
    let mut root = node(0, Role::Window, "Host");
    root.children = vec![NodeId(1), NodeId(2)];
    let first = node(1, Role::Group, "First");
    let second = node(2, Role::Group, "Second");
    host.nodes
        .extend([(NodeId(0), root), (NodeId(1), first), (NodeId(2), second)]);

    let guest = simple_guest(Rect::new(0.dp(), 0.dp(), 40.dp(), 20.dp()), "Only Once");
    let composed = GraftedAccessibility {
        host: &host,
        host_grafts: [
            (NodeId(1), graft_node(namespace)),
            (NodeId(2), graft_node(namespace)),
        ]
        .into(),
        host_focused_graft: None,
        guests: [(
            namespace,
            GraftedTree {
                tree: guest,
                grafts: BTreeMap::new(),
                focused_graft: None,
            },
        )]
        .into(),
    };

    let mut state = SurfaceAccessibility::new(None);
    state.activate();
    let update = publish_tree(&mut state, &composed)?;
    let guest_root_id = state.ids.node(TreeOwner::Graft(namespace), NodeId(0))?;
    let parents: Vec<_> = update
        .nodes
        .iter()
        .filter(|(_, node)| node.children().contains(&guest_root_id))
        .map(|(id, _)| *id)
        .collect();
    assert_eq!(parents.len(), 1);
    Ok(())
}

#[test]
fn nested_grafts_compose_transforms_and_break_cycles() -> Result<(), AccessibilityTestError> {
    let mut namespaces = NamespaceIds::default();
    let outer_ns = namespaces.next_id()?;
    let inner_ns = namespaces.next_id()?;
    let (host, host_grafts) = host_with_graft(
        Rect::new(10.dp(), 20.dp(), 200.dp(), 160.dp()),
        Some(Rect::new(10.dp(), 20.dp(), 200.dp(), 160.dp())),
        scaled_graft_node(outer_ns, 2.0),
    );
    let mut outer_tree = AccessibilityTree {
        revision: 1,
        root: NodeId(0),
        focus: None,
        nodes: BTreeMap::new(),
    };
    let mut outer_root = node(0, Role::Group, "Outer");
    outer_root.bounds = Rect::new(0.dp(), 0.dp(), 100.dp(), 80.dp());
    outer_root.visible_bounds = Some(outer_root.bounds);
    outer_root.children = vec![NodeId(1)];
    let mut outer_slot = node(1, Role::Group, "Inner Slot");
    outer_slot.bounds = Rect::new(5.dp(), 10.dp(), 50.dp(), 40.dp());
    outer_slot.visible_bounds = Some(outer_slot.bounds);
    outer_tree
        .nodes
        .extend([(NodeId(0), outer_root), (NodeId(1), outer_slot)]);

    let inner_tree = simple_guest(Rect::new(4.dp(), 6.dp(), 20.dp(), 10.dp()), "Deep Button");
    let composed = GraftedAccessibility {
        host: &host,
        host_grafts,
        host_focused_graft: Some(outer_ns),
        guests: [
            (
                outer_ns,
                GraftedTree {
                    tree: outer_tree,
                    grafts: [(NodeId(1), graft_node(inner_ns))].into(),
                    focused_graft: Some(inner_ns),
                },
            ),
            (
                inner_ns,
                GraftedTree {
                    tree: inner_tree,
                    grafts: [(NodeId(0), graft_node(outer_ns))].into(),
                    focused_graft: Some(outer_ns),
                },
            ),
        ]
        .into(),
    };

    let mut state = SurfaceAccessibility::new(None);
    state.activate();
    let update = publish_tree(&mut state, &composed)?;
    let deep_button_id = state.ids.node(TreeOwner::Graft(inner_ns), NodeId(1))?;
    let nodes: BTreeMap<_, _> = update.nodes.into_iter().collect();
    assert_eq!(update.focus, deep_button_id);
    assert_eq!(
        nodes[&deep_button_id].bounds(),
        Some(accesskit::Rect::new(28.0, 52.0, 68.0, 72.0))
    );
    Ok(())
}

#[test]
fn a_fully_clipped_graft_clips_guest_nodes_and_text_runs_to_zero_size()
-> Result<(), AccessibilityTestError> {
    let mut namespaces = NamespaceIds::default();
    let namespace = namespaces.next_id()?;
    let (host, host_grafts) = host_with_graft(
        Rect::new(50.dp(), 40.dp(), 120.dp(), 80.dp()),
        None,
        graft_node(namespace),
    );
    let mut guest = simple_guest(Rect::new(10.dp(), 20.dp(), 40.dp(), 20.dp()), "Hidden");
    if let Some(button) = guest.nodes.get_mut(&NodeId(1)) {
        button.text = Some(AccessibleText {
            value: "hi".into(),
            runs: vec![AccessibleTextRun {
                start: 0,
                text: "hi".into(),
                line: 0,
                selectable_lengths: vec![1, 1],
                character_bounds: vec![
                    Rect::new(10.dp(), 20.dp(), 10.dp(), 12.dp()),
                    Rect::new(20.dp(), 20.dp(), 10.dp(), 12.dp()),
                ],
                ..AccessibleTextRun::default()
            }],
            ..AccessibleText::default()
        });
    }
    let composed = GraftedAccessibility {
        host: &host,
        host_grafts,
        host_focused_graft: None,
        guests: [(
            namespace,
            GraftedTree {
                tree: guest,
                grafts: BTreeMap::new(),
                focused_graft: None,
            },
        )]
        .into(),
    };

    let mut state = SurfaceAccessibility::new(None);
    state.activate();
    let update = publish_tree(&mut state, &composed)?;
    let button_id = state.ids.node(TreeOwner::Graft(namespace), NodeId(1))?;
    let run_id = state.ids.run(TreeOwner::Graft(namespace), NodeId(1), 0)?;
    let nodes: BTreeMap<_, _> = update.nodes.into_iter().collect();
    for id in [button_id, run_id] {
        let bounds = nodes[&id]
            .bounds()
            .ok_or(AccessibilityTestError::MissingNode(NodeId(1)))?;
        assert_eq!(bounds.x1 - bounds.x0, 0.0);
        assert_eq!(bounds.y1 - bounds.y0, 0.0);
    }
    Ok(())
}

#[test]
fn focus_on_a_hidden_graft_falls_back_to_an_emitted_host_node() -> Result<(), AccessibilityTestError>
{
    let mut namespaces = NamespaceIds::default();
    let namespace = namespaces.next_id()?;
    let mut host = AccessibilityTree {
        revision: 1,
        root: NodeId(0),
        focus: None,
        nodes: BTreeMap::new(),
    };
    host.nodes
        .extend([(NodeId(0), node(0, Role::Window, "Host"))]);
    let guest = simple_guest(Rect::new(0.dp(), 0.dp(), 40.dp(), 20.dp()), "Unattached");
    let composed = GraftedAccessibility {
        host: &host,
        host_grafts: BTreeMap::new(),
        host_focused_graft: Some(namespace),
        guests: [(
            namespace,
            GraftedTree {
                tree: guest,
                grafts: BTreeMap::new(),
                focused_graft: None,
            },
        )]
        .into(),
    };

    let mut state = SurfaceAccessibility::new(None);
    state.activate();
    let update = publish_tree(&mut state, &composed)?;
    let host_root = state.ids.node(TreeOwner::Host, NodeId(0))?;
    assert_eq!(update.focus, host_root);
    assert!(update.nodes.iter().any(|(id, _)| *id == update.focus));
    Ok(())
}

fn guest_with_text_runs() -> AccessibilityTree {
    let mut guest = AccessibilityTree {
        revision: 1,
        root: NodeId(0),
        focus: None,
        nodes: BTreeMap::new(),
    };
    let mut guest_root = node(0, Role::Group, "Root");
    guest_root.children = vec![NodeId(1), NodeId(2)];
    let mut field = node(1, Role::TextInput, "Field");
    field.actions = [ActionKind::SetTextSelection].into();
    field.text = Some(AccessibleText {
        value: "ab".into(),
        runs: vec![AccessibleTextRun {
            start: 0,
            text: "ab".into(),
            line: 0,
            selectable_lengths: vec![1, 1],
            character_bounds: vec![
                Rect::new(5.dp(), 4.dp(), 8.dp(), 12.dp()),
                Rect::new(13.dp(), 4.dp(), 10.dp(), 12.dp()),
            ],
            ..AccessibleTextRun::default()
        }],
        ..AccessibleText::default()
    });
    let mut overflowing = node(2, Role::Text, "Overflowing");
    overflowing.text = Some(AccessibleText {
        value: "a".into(),
        runs: vec![AccessibleTextRun {
            start: 0,
            text: "a".into(),
            line: 0,
            selectable_lengths: vec![usize::MAX, 2],
            ..AccessibleTextRun::default()
        }],
        ..AccessibleText::default()
    });
    guest.nodes.extend([
        (NodeId(0), guest_root),
        (NodeId(1), field),
        (NodeId(2), overflowing),
    ]);
    guest
}

#[test]
fn guest_text_runs_scale_and_translate_and_route_text_selection_safely()
-> Result<(), AccessibilityTestError> {
    let mut namespaces = NamespaceIds::default();
    let namespace = namespaces.next_id()?;
    let (host, host_grafts) = host_with_graft(
        Rect::new(20.dp(), 10.dp(), 200.dp(), 100.dp()),
        Some(Rect::new(20.dp(), 10.dp(), 200.dp(), 100.dp())),
        scaled_graft_node(namespace, 2.0),
    );
    let composed = GraftedAccessibility {
        host: &host,
        host_grafts,
        host_focused_graft: None,
        guests: [(
            namespace,
            GraftedTree {
                tree: guest_with_text_runs(),
                grafts: BTreeMap::new(),
                focused_graft: None,
            },
        )]
        .into(),
    };

    let mut state = SurfaceAccessibility::new(None);
    state.activate();
    let update = publish_tree(&mut state, &composed)?;
    let run_id = state.ids.run(TreeOwner::Graft(namespace), NodeId(1), 0)?;
    let nodes: BTreeMap<_, _> = update.nodes.into_iter().collect();
    let run = &nodes[&run_id];
    assert_eq!(
        run.bounds(),
        Some(accesskit::Rect::new(30.0, 18.0, 66.0, 42.0))
    );
    assert_eq!(run.character_positions(), Some([0.0, 16.0].as_slice()));
    assert_eq!(run.character_widths(), Some([16.0, 20.0].as_slice()));

    let field_id = state.ids.node(TreeOwner::Graft(namespace), NodeId(1))?;
    let selection = accesskit::TextSelection {
        anchor: accesskit::TextPosition {
            node: run_id,
            character_index: 0,
        },
        focus: accesskit::TextPosition {
            node: run_id,
            character_index: 2,
        },
    };
    let targeted = state
        .action(
            request(
                Action::SetTextSelection,
                field_id,
                Some(ActionData::SetTextSelection(selection)),
            ),
            &composed,
        )
        .ok_or(AccessibilityTestError::RefusedAction)?;
    assert_eq!(targeted.owner, TreeOwner::Graft(namespace));
    assert_eq!(targeted.request.target, NodeId(1));
    assert_eq!(
        targeted.request.action,
        AccessibilityAction::SetTextSelection(TextSelection {
            anchor: 0,
            focus: 2,
        })
    );
    Ok(())
}

struct RecordingProcessGuest {
    active: Rc<Cell<bool>>,
}

impl ProcessGuest for RecordingProcessGuest {
    fn wake_on_arrival(&self, _wake: Outlet<()>) {}
    fn deliver(&self, _delivery: GraftDelivery) {}
    fn receive(&self) -> Vec<BubbleTicket> {
        Vec::new()
    }
    fn needs_frame(&self, _now: Duration) -> bool {
        false
    }
    fn next_deadline(&self) -> Option<Duration> {
        None
    }
    fn frame_into(
        &self,
        _viewport: Viewport,
        _timing: FrameTime,
        _sink: &mut dyn ChangeSink<Error = Closed>,
    ) -> Result<(), Closed> {
        Ok(())
    }
    fn presented(&self, _at: Duration, _refresh: Option<Duration>) {}
    fn cursor(&self) -> Cursor {
        Cursor::default()
    }
    fn text_session(&self) -> Option<TextSession> {
        None
    }
    fn apply_text(&self, _command: TextCommand) {}
    fn set_accessibility_active(&self, active: bool) {
        self.active.set(active);
    }
    fn accessibility_revision(&self) -> Option<u64> {
        None
    }
    fn accessibility_tree(&self) -> Option<AccessibilityTree> {
        None
    }
    fn accessibility_action(&self, _request: ActionRequest) -> ActionOutcome {
        ActionOutcome::Ignored(IgnoredBecause::UnknownTarget)
    }
}

fn frame_host_and_guests(
    hosted: &HostedViews,
    surface: SurfaceId,
    host: &mut View,
    viewport: Viewport,
) {
    let mut sink = RecordedScene::default();
    drop(frame_into(host, viewport, &mut NoText, &mut sink));
    for (guest, guest_viewport) in hosted.guests_in(host) {
        guest.set_host(crate::hosted_views::Host::Surface(surface));
        if let Some(guest_view) = guest.view() {
            let mut guest_view = guest_view.borrow_mut();
            drop(frame_into(
                &mut guest_view,
                guest_viewport,
                &mut NoText,
                &mut sink,
            ));
            for (deep, _) in hosted.guests_in(&guest_view) {
                deep.set_host(crate::hosted_views::Host::Hosted(guest.namespace()));
            }
        }
    }
}

fn open_configured_host(
    records: &mut SurfaceRecords,
    view: View,
    size: Size,
) -> Result<SurfaceId, crate::view_actor::ViewError> {
    let surface = records.open(view, size, Density::ONE, Some("Host".into()))?;
    assert_eq!(
        records.handle(
            surface,
            &SurfaceEvent::Configured {
                width: None,
                height: None,
                token: None,
                window: None,
            },
        ),
        None
    );
    Ok(surface)
}

#[test]
fn in_process_guests_splice_focus_and_deactivate_nested_guests_on_release()
-> crate::test_error::TestResult {
    let hosted = crate::test_host::closed_hosted_views();
    let inner_active = Rc::new(Cell::new(false));
    let nested = hosted.create_for_process(RecordingProcessGuest {
        active: Rc::clone(&inner_active),
    })?;
    let clicked = Rc::new(Cell::new(false));
    let clicking = Rc::clone(&clicked);
    let in_process = hosted.create(move |ui| {
        let clicking = Rc::clone(&clicking);
        let nested_for_view = nested.clone();
        ui.layout(
            Axis::Vertical,
            Modifier::new().size(120.dp(), 80.dp()),
            move |ui| {
                ui.spacer(
                    60.dp(),
                    30.dp(),
                    Modifier::new()
                        .semantics_with(|semantics| semantics.role = Some(Role::Button))
                        .accessible_name("In-Process Button")
                        .focusable(true)
                        .on_activate(move |_| clicking.set(true)),
                );
                nested_for_view.graft(ui, Size::new(40.dp(), 20.dp()), Modifier::new());
            },
        );
    })?;

    let show_guest = lavashell_core::reactive::State::new(true);
    let showing = show_guest.clone();
    let mut records = SurfaceRecords::new(&PreferenceOverrides::default(), hosted.clone());
    let view = View::new(lavashell_test_fixtures::facts(), move |ui| {
        ui.layout(
            Axis::Vertical,
            Modifier::new().size(200.dp(), 120.dp()),
            |ui| {
                if showing.get() {
                    in_process.graft(ui, Size::new(120.dp(), 80.dp()), Modifier::new());
                }
            },
        );
    });
    let size = Size::new(200.dp(), 120.dp());
    let viewport = Viewport::new(size, Density::ONE);
    let surface = open_configured_host(&mut records, view, size)?;
    let frame_all = |host: &mut View, viewport: Viewport| -> Result<(), std::convert::Infallible> {
        frame_host_and_guests(&hosted, surface, host, viewport);
        Ok(())
    };
    if let Some(host_view) = records.open_view_mut(surface) {
        frame_host_and_guests(&hosted, surface, host_view, viewport);
    }

    let outcome = records.handle_accessibility(AccessibilityEvent::Activate(surface), frame_all);
    assert!(outcome.failures.is_empty());
    assert!(inner_active.get());
    let Some(AccessibilityRequest::Publish { tree, .. }) = outcome.publish else {
        return Err(AccessibilityTestError::NotPublished.into());
    };
    let button_id = tree
        .nodes
        .iter()
        .find(|(_, node)| node.label() == Some("In-Process Button"))
        .map(|(id, _)| *id)
        .ok_or(AccessibilityTestError::MissingNode(NodeId(0)))?;

    let focus_outcome = records.handle_accessibility(
        AccessibilityEvent::Action(surface, request(Action::Focus, button_id, None)),
        frame_all,
    );
    assert!(focus_outcome.failures.is_empty());
    let Some(AccessibilityRequest::Publish {
        tree: focused_tree, ..
    }) = focus_outcome.publish
    else {
        return Err(AccessibilityTestError::NotPublished.into());
    };
    assert_eq!(focused_tree.focus, button_id);

    let click_outcome = records.handle_accessibility(
        AccessibilityEvent::Action(surface, request(Action::Click, button_id, None)),
        frame_all,
    );
    assert!(click_outcome.failures.is_empty());
    assert!(clicked.get());

    show_guest.set(false);
    if let Some(host_view) = records.open_view_mut(surface) {
        host_view.invalidate();
        frame_host_and_guests(&hosted, surface, host_view, viewport);
    }
    records.release_ungrafted_guests();
    assert!(!inner_active.get());
    Ok(())
}
