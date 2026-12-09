// SPDX-License-Identifier: GPL-3.0-only
#![forbid(unsafe_code)]
mod accessible_nodes;
mod collected_changes;
mod node_actions;
mod virtual_views;

use super::screen::ScreenMessage;
use super::served_capabilities::ServedCapability;
use super::surface_followers::{ShownChange, SurfaceFollower};
use super::{AospError, AospReports, HostScreen, RunEnded};
use crate::accessibility::{
    AccessibilityEventSink, AccessibleAction, AccessibleActionOutcome, AccessibleChange,
    AccessibleNode, AccessibleView, FocusKind,
};
use crate::input::{PixelPosition, ShownSurface};
use crate::native_api::NativeApi;
use accessible_nodes::{NodeReading, exposed, input_focus};
use accesskit::TreeUpdate;
use accesskit_consumer::{Tree, common_filter};
use collected_changes::{Collected, CollectedChanges};
use lavashell_core::surface::SurfaceId;
use lavashell_platform::{AccessibilityEvent, AccessibilityRequest, Capability};
use node_actions::{action_request, is_offered};
use std::sync::mpsc;
use virtual_views::VirtualViews;

inventory::submit! { ServedCapability(Capability::Accessibility) }

pub(crate) enum AccessibilityMessage {
    SinkAttached(Box<dyn AccessibilityEventSink>),
    EnabledChanged(bool, mpsc::SyncSender<()>),
    NodeAsked(AccessibleView, mpsc::SyncSender<Option<AccessibleNode>>),
    FocusAsked(FocusKind, mpsc::SyncSender<Option<AccessibleView>>),
    ActionAsked(
        AccessibleView,
        AccessibleAction,
        mpsc::SyncSender<AccessibleActionOutcome>,
    ),
    TouchExplored(
        Option<PixelPosition>,
        mpsc::SyncSender<Option<AccessibleView>>,
    ),
}

impl<P: NativeApi> HostScreen<P> {
    pub fn attach_accessibility_events(&self, sink: impl AccessibilityEventSink + 'static) {
        let attached = AccessibilityMessage::SinkAttached(Box::new(sink));
        self.send(ScreenMessage::Accessibility(attached));
    }

    pub fn accessibility_enabled(&self, enabled: bool) -> Result<(), RunEnded> {
        self.ask_accessibility(|reply| AccessibilityMessage::EnabledChanged(enabled, reply))
    }

    pub fn accessible_node(
        &self,
        view: AccessibleView,
    ) -> Result<Option<AccessibleNode>, RunEnded> {
        self.ask_accessibility(|reply| AccessibilityMessage::NodeAsked(view, reply))
    }

    pub fn focused_accessible_view(
        &self,
        kind: FocusKind,
    ) -> Result<Option<AccessibleView>, RunEnded> {
        self.ask_accessibility(|reply| AccessibilityMessage::FocusAsked(kind, reply))
    }

    pub fn perform_accessible_action(
        &self,
        view: AccessibleView,
        action: AccessibleAction,
    ) -> Result<AccessibleActionOutcome, RunEnded> {
        self.ask_accessibility(|reply| AccessibilityMessage::ActionAsked(view, action, reply))
    }

    pub fn explore_by_touch(
        &self,
        position: Option<PixelPosition>,
    ) -> Result<Option<AccessibleView>, RunEnded> {
        self.ask_accessibility(|reply| AccessibilityMessage::TouchExplored(position, reply))
    }

    fn ask_accessibility<T>(
        &self,
        question: impl FnOnce(mpsc::SyncSender<T>) -> AccessibilityMessage,
    ) -> Result<T, RunEnded> {
        let (reply, answer) = mpsc::sync_channel(1);
        self.send(ScreenMessage::Accessibility(question(reply)));
        answer.recv().map_err(|mpsc::RecvError| RunEnded)
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Reading {
    Off,
    On(SurfaceId),
}

struct ShownTree {
    surface: ShownSurface,
    tree: Option<Tree>,
}

impl ShownTree {
    fn published(&self) -> Option<(ShownSurface, &Tree)> {
        Some((self.surface, self.tree.as_ref()?))
    }
}

pub(super) struct ScreenAccessibility {
    sink: Option<Box<dyn AccessibilityEventSink>>,
    enabled: bool,
    window_focused: bool,
    reading: Reading,
    shown: Option<ShownTree>,
    views: VirtualViews,
    accessibility_focus: Option<AccessibleView>,
    hovered: Option<AccessibleView>,
}

impl Default for ScreenAccessibility {
    fn default() -> Self {
        Self {
            sink: None,
            enabled: false,
            window_focused: false,
            reading: Reading::Off,
            shown: None,
            views: VirtualViews::default(),
            accessibility_focus: None,
            hovered: None,
        }
    }
}

impl ScreenAccessibility {
    pub(super) fn handle<P: NativeApi>(
        &mut self,
        message: AccessibilityMessage,
        reports: &AospReports<P>,
    ) -> Result<(), AospError> {
        match message {
            AccessibilityMessage::SinkAttached(sink) => self.sink = Some(sink),
            AccessibilityMessage::EnabledChanged(enabled, reply) => {
                self.change_enabled(enabled, reports);
                answer(&reply, ());
            }
            AccessibilityMessage::NodeAsked(view, reply) => answer(&reply, self.read_node(view)?),
            AccessibilityMessage::FocusAsked(kind, reply) => {
                answer(&reply, self.focused_view(kind)?);
            }
            AccessibilityMessage::ActionAsked(view, action, reply) => {
                answer(&reply, self.perform(view, action, reports));
            }
            AccessibilityMessage::TouchExplored(position, reply) => {
                answer(&reply, self.explore(position)?);
            }
        }
        Ok(())
    }

    pub(super) fn activate_configured<P: NativeApi>(
        &mut self,
        configured: Option<ShownSurface>,
        reports: &AospReports<P>,
    ) {
        let Some(surface) = configured.filter(|_| self.enabled) else {
            return;
        };
        match &mut self.shown {
            Some(shown) if shown.surface.id == surface.id => shown.surface = surface,
            unactivated => {
                *unactivated = Some(ShownTree {
                    surface,
                    tree: None,
                });
                self.reading = Reading::On(surface.id);
                reports.report(AccessibilityEvent::Activate(surface.id));
            }
        }
    }

    pub(super) fn execute(&mut self, request: AccessibilityRequest) -> Result<(), AospError> {
        match request {
            AccessibilityRequest::Publish { surface, tree } => self.publish(surface, *tree),
            AccessibilityRequest::SetWindowFocus { focused, .. } => {
                self.window_focused = focused;
                self.update_tree(|tree, changes| {
                    tree.update_host_focus_state_and_process_changes(focused, changes);
                })
            }
        }
    }

    fn change_enabled<P: NativeApi>(&mut self, enabled: bool, reports: &AospReports<P>) {
        self.enabled = enabled;
        if enabled {
            return;
        }
        if let Reading::On(surface) = self.reading {
            reports.report(AccessibilityEvent::Deactivate(surface));
        }
        self.reading = Reading::Off;
        self.forget_shown_tree();
    }

    fn publish(&mut self, surface: SurfaceId, update: TreeUpdate) -> Result<(), AospError> {
        let Some(shown) = (self.shown.as_mut()).filter(|shown| shown.surface.id == surface) else {
            log::debug!(
                "the runtime published the tree of a surface that this screen does not read"
            );
            return Ok(());
        };
        if shown.tree.is_some() {
            return self
                .update_tree(|tree, changes| tree.update_and_process_changes(update, changes));
        }
        if update.tree.is_none() {
            log::warn!(
                "the runtime published a first tree update without tree information, so the screen waits for a full tree"
            );
            return Ok(());
        }
        shown.tree = Some(Tree::new(update, self.window_focused));
        self.send(vec![AccessibleChange::ContentChanged(AccessibleView::Host)]);
        Ok(())
    }

    fn update_tree(
        &mut self,
        update: impl FnOnce(&mut Tree, &mut CollectedChanges<'_>),
    ) -> Result<(), AospError> {
        let Some(tree) = self.shown.as_mut().and_then(|shown| shown.tree.as_mut()) else {
            return Ok(());
        };
        let mut collected = CollectedChanges::new(&mut self.views);
        update(tree, &mut collected);
        let Collected { changes, forgotten } = collected.finish(tree.state())?;
        let lost = |view: &AccessibleView| forgotten.contains(view);
        if self.accessibility_focus.as_ref().is_some_and(lost) {
            self.accessibility_focus = None;
        }
        if self.hovered.as_ref().is_some_and(lost) {
            self.hovered = None;
        }
        self.send(changes);
        Ok(())
    }

    fn read_node(&mut self, view: AccessibleView) -> Result<Option<AccessibleNode>, AospError> {
        let Some((surface, tree)) = self.shown.as_ref().and_then(ShownTree::published) else {
            return Ok(None);
        };
        let Some(node) = self.views.node_of(view, tree.state()) else {
            return Ok(None);
        };
        let mut reading = NodeReading {
            views: &mut self.views,
            shown: surface,
            accessibility_focused: self.accessibility_focus == Some(view),
        };
        reading.read(&node).map(Some)
    }

    fn focused_view(&mut self, kind: FocusKind) -> Result<Option<AccessibleView>, AospError> {
        match kind {
            FocusKind::Accessibility => Ok(self.accessibility_focus),
            FocusKind::Input => {
                let Some(tree) = self.shown.as_ref().and_then(|shown| shown.tree.as_ref()) else {
                    return Ok(None);
                };
                (input_focus(tree.state()))
                    .map(|focused| self.views.view_of(&focused))
                    .transpose()
            }
        }
    }

    fn perform<P: NativeApi>(
        &mut self,
        view: AccessibleView,
        action: AccessibleAction,
        reports: &AospReports<P>,
    ) -> AccessibleActionOutcome {
        let Some((surface, tree)) = self.shown.as_ref().and_then(ShownTree::published) else {
            return AccessibleActionOutcome::UnknownView;
        };
        let Some(node) = self.views.node_of(view, tree.state()) else {
            return AccessibleActionOutcome::UnknownView;
        };
        let accessibility_focused = self.accessibility_focus == Some(view);
        if !is_offered(&node, action.kind(), accessibility_focused) {
            return AccessibleActionOutcome::NotOffered;
        }
        match action {
            AccessibleAction::AccessibilityFocus => {
                self.move_accessibility_focus(Some(view));
                AccessibleActionOutcome::AccessibilityFocusMoved
            }
            AccessibleAction::ClearAccessibilityFocus => {
                self.move_accessibility_focus(None);
                AccessibleActionOutcome::AccessibilityFocusMoved
            }
            action => match action_request(&node, action) {
                Some(request) => {
                    reports.report(AccessibilityEvent::Action(surface.id, request));
                    AccessibleActionOutcome::Requested
                }
                None => AccessibleActionOutcome::UnusableArguments,
            },
        }
    }

    fn move_accessibility_focus(&mut self, view: Option<AccessibleView>) {
        let cleared = self.accessibility_focus.take();
        self.accessibility_focus = view;
        let changes = (cleared.map(AccessibleChange::AccessibilityFocusCleared))
            .into_iter()
            .chain(view.map(AccessibleChange::AccessibilityFocused))
            .collect();
        self.send(changes);
    }

    fn explore(
        &mut self,
        position: Option<PixelPosition>,
    ) -> Result<Option<AccessibleView>, AospError> {
        let published = self.shown.as_ref().and_then(ShownTree::published);
        let hovered = match (position, published) {
            (Some(position), Some((surface, tree))) => {
                let at = surface.point(position.x, position.y);
                let point = accesskit::Point::new(at.x.get(), at.y.get());
                (tree.state().root().node_at_point(point, &common_filter))
                    .map(|node| exposed(&node))
                    .filter(|node| !node.is_root())
                    .map(|node| self.views.view_of(&node))
                    .transpose()?
            }
            (None, _) | (Some(_), None) => None,
        };
        if hovered != self.hovered {
            let exited = self.hovered.take();
            self.hovered = hovered;
            let changes = (exited.map(AccessibleChange::HoverExited))
                .into_iter()
                .chain(hovered.map(AccessibleChange::HoverEntered))
                .collect();
            self.send(changes);
        }
        Ok(hovered)
    }

    fn forget_shown_tree(&mut self) {
        self.shown = None;
        self.views.forget_all();
        self.accessibility_focus = None;
        self.hovered = None;
    }

    fn send(&self, changes: Vec<AccessibleChange>) {
        if changes.is_empty() {
            return;
        }
        match &self.sink {
            Some(sink) => sink.send(changes),
            None => log::debug!("no accessibility event sink is attached to receive changes"),
        }
    }
}

impl SurfaceFollower for ScreenAccessibility {
    fn follow<P: NativeApi>(&mut self, change: ShownChange, _: &AospReports<P>) {
        match change {
            ShownChange::Shown(_) => {}
            ShownChange::Hidden => self.forget_shown_tree(),
            ShownChange::Dropped => {
                self.reading = Reading::Off;
                self.forget_shown_tree();
            }
        }
    }
}

fn answer<T>(reply: &mpsc::SyncSender<T>, value: T) {
    if reply.send(value).is_err() {
        log::debug!("the caller that asked about accessibility stopped waiting for the answer");
    }
}
