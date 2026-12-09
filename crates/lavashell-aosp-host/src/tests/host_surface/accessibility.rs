// SPDX-License-Identifier: GPL-3.0-only
mod actions;
mod changes;
mod hover;
mod nodes;
mod served;

use super::{
    Host, SIDE, ScreenMessage, Sent, TestError, configured, create, display, displayed,
    first_surface, two_pixels_per_dp, window,
};
use crate::accessibility::{
    AccessibilityEventSink, AccessibleAction, AccessibleActionOutcome, AccessibleChange,
    AccessibleNode, AccessibleView, FocusKind,
};
use crate::host::AospError;
use crate::host::accessible_tree::AccessibilityMessage;
use crate::input::PixelPosition;
use crate::tests::simulated::{DisplaySurface, HostLink};
use crate::tests::warnings;
use accesskit::{
    Action, Live, Node, NodeId, Rect, Role, TextPosition, TextSelection, Toggled, TreeId, TreeInfo,
    TreeUpdate,
};
use lavashell_core::prelude::Px;
use lavashell_core::surface::SurfaceId;
use lavashell_platform::{
    AccessibilityEvent, AccessibilityRequest, Capability, PlatformRequest, SurfaceEvent,
};
use std::sync::mpsc;

const ROOT: NodeId = NodeId(0);
const BUTTON: NodeId = NodeId(1);
const FIELD: NodeId = NodeId(2);
const RUN: NodeId = NodeId(3);
const SLIDER: NodeId = NodeId(4);
const LIST: NodeId = NodeId(5);
const ROW: NodeId = NodeId(6);
const MENU: NodeId = NodeId(7);
const HEADING: NodeId = NodeId(8);
const PASSWORD: NodeId = NodeId(9);
const GROUP: NodeId = NodeId(10);
const LABEL: NodeId = NodeId(11);
const CHECK: NodeId = NodeId(12);

const FIELD_TEXT: &str = "a🙂b";

struct Fixture {
    nodes: Vec<(NodeId, Node)>,
    focus: NodeId,
}

impl Fixture {
    fn new() -> Self {
        let field_run = text_run(FIELD_TEXT, vec![1, 4, 1]);
        let nodes = vec![
            (ROOT, {
                let mut root = bounded(Role::Window, (0.0, 0.0, 8.0, 8.0));
                root.set_label("app");
                root.set_children(vec![
                    BUTTON, FIELD, SLIDER, LIST, ROW, MENU, HEADING, PASSWORD, GROUP,
                ]);
                root
            }),
            (BUTTON, {
                let mut button = bounded(Role::Button, (1.0, 1.0, 3.0, 2.0));
                button.set_label("Send");
                for action in [
                    Action::Click,
                    Action::Focus,
                    Action::ShowContextMenu,
                    Action::ScrollIntoView,
                ] {
                    button.add_action(action);
                }
                button
            }),
            (FIELD, {
                let mut field = bounded(Role::TextInput, (0.0, 3.0, 8.0, 4.0));
                field.set_value(FIELD_TEXT);
                field.set_children(vec![RUN]);
                for action in [
                    Action::Focus,
                    Action::Blur,
                    Action::SetValue,
                    Action::SetTextSelection,
                ] {
                    field.add_action(action);
                }
                field.set_text_selection(selection(1, 2));
                field
            }),
            (RUN, field_run),
            (SLIDER, {
                let mut slider = bounded(Role::Slider, (0.0, 4.0, 8.0, 5.0));
                slider.set_label("Volume");
                slider.set_min_numeric_value(0.0);
                slider.set_max_numeric_value(10.0);
                slider.set_numeric_value(4.0);
                slider.add_action(Action::SetValue);
                slider
            }),
            (LIST, {
                let mut list = bounded(Role::ScrollView, (0.0, 5.0, 4.0, 6.0));
                list.add_action(Action::ScrollUp);
                list.add_action(Action::ScrollDown);
                list
            }),
            (ROW, {
                let mut row = bounded(Role::ScrollView, (4.0, 5.0, 8.0, 6.0));
                row.add_action(Action::ScrollLeft);
                row.add_action(Action::ScrollRight);
                row
            }),
            (MENU, {
                let mut menu = bounded(Role::ComboBox, (0.0, 6.0, 2.0, 7.0));
                menu.set_expanded(false);
                menu.add_action(Action::Expand);
                menu.add_action(Action::Collapse);
                menu
            }),
            (HEADING, {
                let mut heading = bounded(Role::Heading, (2.0, 6.0, 4.0, 7.0));
                heading.set_label("Title");
                heading
            }),
            (PASSWORD, {
                let mut password = bounded(Role::PasswordInput, (4.0, 6.0, 8.0, 7.0));
                password.set_value("");
                password.set_placeholder("Secret");
                password.add_action(Action::SetValue);
                password
            }),
            (GROUP, {
                let mut group = bounded(Role::GenericContainer, (0.0, 7.0, 8.0, 8.0));
                group.set_children(vec![LABEL, CHECK]);
                group
            }),
            (LABEL, {
                let mut label = bounded(Role::Label, (0.0, 7.0, 4.0, 8.0));
                label.set_value("Ready");
                label.set_live(Live::Polite);
                label
            }),
            (CHECK, {
                let mut check = bounded(Role::CheckBox, (4.0, 7.0, 6.0, 8.0));
                check.set_label("Agree");
                check.set_toggled(Toggled::True);
                check.add_action(Action::Click);
                check
            }),
        ];
        Self { nodes, focus: ROOT }
    }

    fn focused_on(self, focus: NodeId) -> Self {
        Self { focus, ..self }
    }

    fn changed(mut self, id: NodeId, change: impl FnOnce(&mut Node)) -> Self {
        if let Some((_, node)) = self.nodes.iter_mut().find(|(node, _)| *node == id) {
            change(node);
        }
        self
    }

    fn with(mut self, id: NodeId, node: Node) -> Self {
        self.nodes.push((id, node));
        self
    }

    fn without(mut self, removed: NodeId) -> Self {
        self.nodes.retain(|(id, _)| *id != removed);
        for (_, parent) in &mut self.nodes {
            if parent.children().contains(&removed) {
                let children: Vec<_> = (parent.children().iter().copied())
                    .filter(|child| *child != removed)
                    .collect();
                parent.set_children(children);
            }
        }
        self
    }

    fn update(self) -> TreeUpdate {
        TreeUpdate {
            nodes: self.nodes,
            tree: Some(TreeInfo::new(ROOT)),
            tree_id: TreeId::ROOT,
            focus: self.focus,
        }
    }
}

fn bounded(role: Role, (x0, y0, x1, y1): (f64, f64, f64, f64)) -> Node {
    let mut node = Node::new(role);
    node.set_bounds(Rect::new(x0, y0, x1, y1));
    node
}

fn text_run(text: &str, character_lengths: Vec<u8>) -> Node {
    let mut run = bounded(Role::TextRun, (0.0, 3.0, 8.0, 4.0));
    run.set_value(text);
    run.set_character_lengths(character_lengths);
    run
}

fn selection(anchor: usize, focus: usize) -> TextSelection {
    TextSelection {
        anchor: TextPosition {
            node: RUN,
            character_index: anchor,
        },
        focus: TextPosition {
            node: RUN,
            character_index: focus,
        },
    }
}

struct FixtureViews {
    button: AccessibleView,
    field: AccessibleView,
    slider: AccessibleView,
    list: AccessibleView,
    row: AccessibleView,
    menu: AccessibleView,
    heading: AccessibleView,
    password: AccessibleView,
    label: AccessibleView,
    check: AccessibleView,
}

struct SentChanges(mpsc::Sender<Vec<AccessibleChange>>);

impl AccessibilityEventSink for SentChanges {
    fn send(&self, changes: Vec<AccessibleChange>) {
        if let Err(mpsc::SendError(lost)) = self.0.send(changes) {
            log::debug!("the test stopped recording before the changes {lost:?}");
        }
    }
}

struct RecordedChanges {
    sender: mpsc::Sender<Vec<AccessibleChange>>,
    changes: mpsc::Receiver<Vec<AccessibleChange>>,
}

impl RecordedChanges {
    fn new() -> Self {
        let (sender, changes) = mpsc::channel();
        Self { sender, changes }
    }

    fn sink(&self) -> SentChanges {
        SentChanges(self.sender.clone())
    }

    fn take(&self) -> Vec<AccessibleChange> {
        self.changes.try_iter().flatten().collect()
    }
}

impl Host {
    fn on_accessibility(&mut self, message: AccessibilityMessage) -> Result<(), AospError> {
        self.on_main_screen(ScreenMessage::Accessibility(message))
    }

    fn attach_changes(&mut self, recorded: &RecordedChanges) -> Result<(), AospError> {
        let attached = AccessibilityMessage::SinkAttached(Box::new(recorded.sink()));
        self.on_accessibility(attached)
    }

    fn enable_accessibility(&mut self, enabled: bool) -> Result<(), TestError> {
        self.ask_accessibility(|reply| AccessibilityMessage::EnabledChanged(enabled, reply))
    }

    fn publish_tree(&mut self, surface: SurfaceId, tree: TreeUpdate) -> Result<(), AospError> {
        let tree = Box::new(tree);
        let published = AccessibilityRequest::Publish { surface, tree };
        self.request(PlatformRequest::Accessibility(published))
    }

    fn publish_first_tree(&mut self, tree: TreeUpdate) -> Result<(), TestError> {
        Ok(self.publish_tree(first_surface()?, tree)?)
    }

    fn focus_window(&mut self, focused: bool) -> Result<(), TestError> {
        let surface = first_surface()?;
        let request = AccessibilityRequest::SetWindowFocus { surface, focused };
        Ok(self.request(PlatformRequest::Accessibility(request))?)
    }

    fn ask_accessibility<T>(
        &mut self,
        question: impl FnOnce(mpsc::SyncSender<T>) -> AccessibilityMessage,
    ) -> Result<T, TestError> {
        let (reply, answer) = mpsc::sync_channel(1);
        self.on_accessibility(question(reply))?;
        answer.recv().map_err(TestError::Unanswered)
    }

    fn node(&mut self, view: AccessibleView) -> Result<Option<AccessibleNode>, TestError> {
        self.ask_accessibility(|reply| AccessibilityMessage::NodeAsked(view, reply))
    }

    fn described(&mut self, view: AccessibleView) -> Result<AccessibleNode, TestError> {
        self.node(view)?.ok_or(TestError::NoAccessibleNode(view))
    }

    fn focused_view(&mut self, kind: FocusKind) -> Result<Option<AccessibleView>, TestError> {
        self.ask_accessibility(|reply| AccessibilityMessage::FocusAsked(kind, reply))
    }

    fn perform(
        &mut self,
        view: AccessibleView,
        action: AccessibleAction,
    ) -> Result<AccessibleActionOutcome, TestError> {
        self.ask_accessibility(|reply| AccessibilityMessage::ActionAsked(view, action, reply))
    }

    fn explore(
        &mut self,
        position: Option<PixelPosition>,
    ) -> Result<Option<AccessibleView>, TestError> {
        self.ask_accessibility(|reply| AccessibilityMessage::TouchExplored(position, reply))
    }

    fn fixture_views(&mut self) -> Result<FixtureViews, TestError> {
        let children = self.described(AccessibleView::Host)?.children;
        let [
            button,
            field,
            slider,
            list,
            row,
            menu,
            heading,
            password,
            label,
            check,
        ] = <[AccessibleView; 10]>::try_from(children).map_err(TestError::AccessibleChildren)?;
        Ok(FixtureViews {
            button,
            field,
            slider,
            list,
            row,
            menu,
            heading,
            password,
            label,
            check,
        })
    }

    fn accessibility_events(&self) -> Result<Vec<AccessibilityEvent>, TestError> {
        let sent = self.sent()?;
        let events = accessibility_events_in(&sent);
        assert_eq!(events.len(), sent.len(), "{sent:?}");
        Ok(events)
    }
}

fn accessibility_events_in(sent: &[Sent]) -> Vec<AccessibilityEvent> {
    (sent.iter())
        .filter_map(|sent| match sent {
            Sent::Accessibility(event) => Some(event.clone()),
            _ => None,
        })
        .collect()
}

struct Reading {
    host: Host,
    recorded: RecordedChanges,
}

struct Published {
    host: Host,
    recorded: RecordedChanges,
    views: FixtureViews,
}

fn reading() -> Result<Reading, TestError> {
    let mut host = displayed(display(two_pixels_per_dp()?))?;
    host.created(window(&DisplaySurface::new(SIDE, SIDE)))?;
    let recorded = RecordedChanges::new();
    host.attach_changes(&recorded)?;
    host.enable_accessibility(true)?;
    host.execute(create(first_surface()?))?;
    let sent = host.sent()?;
    assert_eq!(
        accessibility_events_in(&sent),
        [AccessibilityEvent::Activate(first_surface()?)]
    );
    Ok(Reading { host, recorded })
}

fn published() -> Result<Published, TestError> {
    let Reading { mut host, recorded } = reading()?;
    host.publish_first_tree(Fixture::new().update())?;
    assert_eq!(
        recorded.take(),
        [AccessibleChange::ContentChanged(AccessibleView::Host)]
    );
    let views = host.fixture_views()?;
    Ok(Published {
        host,
        recorded,
        views,
    })
}

fn at(x: f64, y: f64) -> PixelPosition {
    PixelPosition {
        x: Px::new(x),
        y: Px::new(y),
    }
}

#[test]
fn the_host_offers_accessibility() {
    assert!(HostLink::capabilities().contains(&Capability::Accessibility));
}

#[test]
fn enabling_before_the_surface_shows_activates_it_after_it_is_configured() -> Result<(), TestError>
{
    let mut host = displayed(display(two_pixels_per_dp()?))?;
    host.enable_accessibility(true)?;
    host.created(window(&DisplaySurface::new(SIDE, SIDE)))?;
    assert_eq!(host.sent()?, []);
    host.execute(create(first_surface()?))?;
    let sent = host.sent()?;
    let configured_at = (sent.iter())
        .position(|sent| matches!(sent, Sent::Surface(_, SurfaceEvent::Configured { .. })));
    let activated = Sent::Accessibility(AccessibilityEvent::Activate(first_surface()?));
    let activated_at = sent.iter().position(|sent| *sent == activated);
    assert!(
        configured_at.is_some() && activated_at > configured_at,
        "{sent:?}"
    );
    assert_eq!(sent.last(), Some(&activated));
    Ok(())
}

#[test]
fn a_surface_in_a_window_without_pixels_is_activated_once_a_resize_configures_it()
-> Result<(), TestError> {
    let mut host = displayed(display(two_pixels_per_dp()?))?;
    let display_surface = DisplaySurface::new(0, 0);
    host.created(window(&display_surface))?;
    host.enable_accessibility(true)?;
    host.execute(create(first_surface()?))?;
    assert_eq!(accessibility_events_in(&host.sent()?), []);
    display_surface.resize(SIDE, SIDE);
    host.changed()?;
    let sent = host.sent()?;
    let half = SIDE / 2;
    let configured = configured(first_surface()?, half, half);
    let activated = Sent::Accessibility(AccessibilityEvent::Activate(first_surface()?));
    assert_eq!(sent.last(), Some(&activated), "{sent:?}");
    assert!(sent.contains(&configured), "{sent:?}");
    Ok(())
}

#[test]
fn enabling_a_shown_surface_activates_it_and_disabling_deactivates_it() -> Result<(), TestError> {
    let Reading { mut host, recorded } = reading()?;
    host.publish_first_tree(Fixture::new().update())?;
    host.enable_accessibility(true)?;
    assert_eq!(host.accessibility_events()?, []);
    host.enable_accessibility(false)?;
    assert_eq!(
        host.accessibility_events()?,
        [AccessibilityEvent::Deactivate(first_surface()?)]
    );
    assert_eq!(host.node(AccessibleView::Host)?, None);
    host.publish_first_tree(Fixture::new().update())?;
    assert_eq!(host.node(AccessibleView::Host)?, None);
    host.enable_accessibility(true)?;
    assert_eq!(
        host.accessibility_events()?,
        [AccessibilityEvent::Activate(first_surface()?)]
    );
    assert_eq!(
        recorded.take(),
        [AccessibleChange::ContentChanged(AccessibleView::Host)]
    );
    Ok(())
}

#[test]
fn a_surface_shown_again_in_a_new_window_is_activated_again_and_reads_a_new_tree()
-> Result<(), TestError> {
    let Published {
        mut host, recorded, ..
    } = published()?;
    let waiter = host.destroyed()?;
    assert_eq!(host.node(AccessibleView::Host)?, None);
    host.publish_first_tree(Fixture::new().update())?;
    assert_eq!(recorded.take(), []);
    host.execute(lavashell_platform::SurfaceRequest::DetachWindow(
        first_surface()?,
    ))?;
    host.execute(lavashell_platform::SurfaceRequest::Release(first_surface()?))?;
    assert!(waiter.recv().is_ok());
    host.created(window(&DisplaySurface::new(SIDE, SIDE)))?;
    let sent = host.sent()?;
    assert_eq!(
        sent.last(),
        Some(&Sent::Accessibility(AccessibilityEvent::Activate(
            first_surface()?
        )))
    );
    host.publish_first_tree(Fixture::new().update())?;
    assert_eq!(
        recorded.take(),
        [AccessibleChange::ContentChanged(AccessibleView::Host)]
    );
    Ok(())
}

#[test]
fn a_first_update_without_tree_information_is_ignored_until_a_full_tree_arrives()
-> Result<(), TestError> {
    let Reading { mut host, recorded } = reading()?;
    let partial = TreeUpdate {
        tree: None,
        ..Fixture::new().update()
    };
    let logged = warnings(|| host.publish_first_tree(partial))?;
    assert_eq!(logged.len(), 1, "{logged:?}");
    assert_eq!(host.node(AccessibleView::Host)?, None);
    assert_eq!(recorded.take(), []);
    host.publish_first_tree(Fixture::new().update())?;
    assert_eq!(
        recorded.take(),
        [AccessibleChange::ContentChanged(AccessibleView::Host)]
    );
    assert!(host.node(AccessibleView::Host)?.is_some());
    Ok(())
}

#[test]
fn a_tree_of_a_surface_that_is_not_read_is_ignored() -> Result<(), TestError> {
    let mut host = displayed(display(two_pixels_per_dp()?))?;
    host.created(window(&DisplaySurface::new(SIDE, SIDE)))?;
    host.execute(create(first_surface()?))?;
    let recorded = RecordedChanges::new();
    host.attach_changes(&recorded)?;
    host.publish_first_tree(Fixture::new().update())?;
    assert_eq!(host.node(AccessibleView::Host)?, None);
    assert_eq!(recorded.take(), []);
    Ok(())
}

#[test]
fn a_shown_surface_answers_nothing_before_its_first_tree() -> Result<(), TestError> {
    let Reading { mut host, .. } = reading()?;
    assert_eq!(host.node(AccessibleView::Host)?, None);
    assert_eq!(host.focused_view(FocusKind::Input)?, None);
    assert_eq!(
        host.perform(AccessibleView::Host, AccessibleAction::Click)?,
        AccessibleActionOutcome::UnknownView
    );
    assert_eq!(host.explore(Some(at(1.0, 1.0)))?, None);
    Ok(())
}

#[test]
fn a_reading_surface_ignores_changes_without_an_attached_sink() -> Result<(), TestError> {
    let mut host = displayed(display(two_pixels_per_dp()?))?;
    host.created(window(&DisplaySurface::new(SIDE, SIDE)))?;
    host.enable_accessibility(true)?;
    host.execute(create(first_surface()?))?;
    host.publish_first_tree(Fixture::new().update())?;
    assert!(host.node(AccessibleView::Host)?.is_some());
    Ok(())
}
