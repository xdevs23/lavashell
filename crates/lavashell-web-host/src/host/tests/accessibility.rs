// SPDX-License-Identifier: GPL-3.0-only
use super::*;

fn tree(label: &str) -> TreeUpdate {
    let mut button = Node::new(accesskit::Role::Button);
    button.set_label(label);
    let mut window = Node::new(accesskit::Role::Window);
    window.set_children([NodeId(1)]);
    TreeUpdate {
        nodes: vec![(NodeId(0), window), (NodeId(1), button)],
        tree: Some(TreeInfo::new(NodeId(0))),
        tree_id: TreeId::ROOT,
        focus: NodeId(1),
    }
}

fn publish(surface: SurfaceId, label: &str) -> PlatformRequest {
    PlatformRequest::Accessibility(AccessibilityRequest::Publish {
        surface,
        tree: Box::new(tree(label)),
    })
}

#[test]
fn the_tree_is_mirrored_only_while_accessibility_is_active() -> TestResult {
    let mut hosting = Hosting::shown()?;
    let surface = hosting.surface;
    assert_eq!(hosting.request(publish(surface, "Save"))?, []);
    assert_eq!(
        seen(hosting.host.change_accessibility(true)),
        [Seen::Accessibility(AccessibilityEvent::Activate(surface))]
    );
    assert_eq!(seen(hosting.host.change_accessibility(true)), []);
    let mirrored = hosting.request(publish(surface, "Save"))?;
    assert_eq!(
        mirrored.first(),
        Some(&Seen::Browser(BrowserCommand::Aria(
            AriaMutation::CreateElement(NodeId(0))
        )))
    );
    assert_eq!(
        hosting.request(PlatformRequest::Accessibility(
            AccessibilityRequest::SetWindowFocus {
                surface,
                focused: true
            }
        ))?,
        [Seen::Browser(BrowserCommand::Aria(AriaMutation::SetFocus(
            Some(NodeId(1))
        )))]
    );
    assert_eq!(
        seen(hosting.host.change_accessibility(false)),
        [
            Seen::Browser(BrowserCommand::Aria(AriaMutation::RemoveElement(NodeId(0)))),
            Seen::Browser(BrowserCommand::Aria(AriaMutation::RemoveElement(NodeId(1)))),
            Seen::Accessibility(AccessibilityEvent::Deactivate(surface)),
        ]
    );
    Ok(())
}

#[test]
fn an_aria_action_reaches_the_view_as_an_action_request() -> TestResult {
    let mut hosting = Hosting::shown()?;
    let surface = hosting.surface;
    let click = AriaAction {
        node: NodeId(1),
        kind: AriaActionKind::Click,
    };
    assert_eq!(seen(hosting.host.act_on_aria(click.clone())), []);
    assert_eq!(seen(hosting.host.change_accessibility(true)).len(), 1);
    assert_eq!(hosting.request(publish(surface, "Save"))?.len(), 6);
    assert_eq!(
        seen(hosting.host.act_on_aria(click)),
        [Seen::Accessibility(AccessibilityEvent::Action(
            surface,
            ActionRequest {
                action: Action::Click,
                target_tree: TreeId::ROOT,
                target_node: NodeId(1),
                data: None,
            }
        ))]
    );
    Ok(())
}

#[test]
fn a_surface_shown_while_active_is_activated() -> TestResult {
    let mut hosting = Hosting::laid_out()?;
    let surface = hosting.surface;
    assert_eq!(seen(hosting.host.change_accessibility(true)), []);
    let created = hosting.request(create(surface, window_role(WindowPlacement::Windowed)))?;
    assert_eq!(
        created.last(),
        Some(&Seen::Accessibility(AccessibilityEvent::Activate(surface)))
    );
    Ok(())
}

fn activated_after_configured(surface: SurfaceId) -> [Seen; 3] {
    [
        Seen::Surface(surface, SurfaceEvent::ScaleChanged(PixelScale::SQUARE)),
        configured(surface, 400.0, 300.0, Some(tiled_window())),
        Seen::Accessibility(AccessibilityEvent::Activate(surface)),
    ]
}

#[test]
fn accessibility_active_before_the_layout_activates_the_surface_once_configured() -> TestResult {
    let mut host = WebHost::new(OUTPUT, ShortcutModifier::Control);
    let surface = issued_surface_id(0)?;
    assert_eq!(seen(host.change_accessibility(true)), []);
    let created = seen(host.request(create(surface, window_role(WindowPlacement::Windowed)))?);
    assert!(
        !created.contains(&Seen::Accessibility(AccessibilityEvent::Activate(surface))),
        "the surface was activated before it was configured: {created:?}"
    );
    let laid_out = seen(host.change_layout(layout(400.0, 300.0, 1.0))?);
    assert!(
        laid_out.ends_with(&activated_after_configured(surface)),
        "{laid_out:?}"
    );
    Ok(())
}

#[test]
fn accessibility_turned_on_before_the_layout_activates_the_surface_once_configured() -> TestResult {
    let mut host = WebHost::new(OUTPUT, ShortcutModifier::Control);
    let surface = issued_surface_id(0)?;
    assert_eq!(
        seen(host.request(create(surface, window_role(WindowPlacement::Windowed)))?).len(),
        3
    );
    assert_eq!(seen(host.change_accessibility(true)), []);
    assert_eq!(
        host.act_on_aria(AriaAction {
            node: NodeId(0),
            kind: AriaActionKind::Click,
        })
        .len(),
        0
    );
    let laid_out = seen(host.change_layout(layout(400.0, 300.0, 1.0))?);
    assert!(
        laid_out.ends_with(&activated_after_configured(surface)),
        "{laid_out:?}"
    );
    Ok(())
}

#[test]
fn accessibility_turned_off_again_before_the_layout_neither_activates_nor_deactivates() -> TestResult
{
    let mut host = WebHost::new(OUTPUT, ShortcutModifier::Control);
    let surface = issued_surface_id(0)?;
    assert_eq!(
        seen(host.request(create(surface, window_role(WindowPlacement::Windowed)))?).len(),
        3
    );
    assert_eq!(seen(host.change_accessibility(true)), []);
    assert_eq!(seen(host.change_accessibility(false)), []);
    let laid_out = seen(host.change_layout(layout(400.0, 300.0, 1.0))?);
    assert_eq!(
        laid_out.last(),
        Some(&configured(surface, 400.0, 300.0, Some(tiled_window())))
    );
    Ok(())
}
