// SPDX-License-Identifier: GPL-3.0-only
use super::{Error, Record, SurfaceRecords};
use crate::accessibility::{Republish, TreeOwner};
use crate::hosted_views::HostedViews;
use lavashell_core::accessibility::{AccessibilityAction, ActionError, ActionOutcome};
use lavashell_core::geometry::Viewport;
use lavashell_core::surface::SurfaceId;
use lavashell_core::view::View;
use lavashell_platform::{AccessibilityEvent, AccessibilityRequest};

#[derive(Debug, thiserror::Error)]
pub enum AccessibilityFailure<E> {
    #[error("a surface could not show the frame that an assistive technology reads")]
    Show(#[source] E),
    #[error("the app could not perform an action requested by an assistive technology")]
    PerformAction(#[source] ActionError),
    #[error("the accessibility tree of a surface could not be published")]
    Publish(#[source] Error),
}

#[must_use]
pub struct AccessibilityOutcome<E> {
    pub publish: Option<AccessibilityRequest>,
    pub failures: Vec<AccessibilityFailure<E>>,
}

impl<E> Default for AccessibilityOutcome<E> {
    fn default() -> Self {
        Self {
            publish: None,
            failures: Vec::new(),
        }
    }
}

impl SurfaceRecords {
    pub(crate) fn is_accessibility_active(&self, surface: SurfaceId) -> bool {
        self.open_record(surface)
            .is_some_and(|record| record.accessibility.is_active())
    }

    pub fn handle_accessibility<E>(
        &mut self,
        event: AccessibilityEvent,
        mut show: impl FnMut(&mut View, Viewport) -> Result<(), E>,
    ) -> AccessibilityOutcome<E> {
        let surface = event.surface();
        let hosted = self.hosted.clone();
        let Some(record) = self.open_record_mut(surface) else {
            return AccessibilityOutcome::default();
        };
        let request = match event {
            AccessibilityEvent::Deactivate(_) => {
                record.accessibility.deactivate();
                record.view.set_accessibility_active(false);
                record.view.set_accessibility_text_geometry(false);
                hosted.set_accessibility_active_in(surface, false);
                return AccessibilityOutcome::default();
            }
            AccessibilityEvent::Activate(_) => {
                record.accessibility.activate();
                record.view.set_accessibility_active(true);
                record.view.set_accessibility_text_geometry(true);
                hosted.set_accessibility_active_in(surface, true);
                None
            }
            AccessibilityEvent::Action(_, request) => Some(request),
        };
        if !record.lifecycle.is_configured() {
            return AccessibilityOutcome::default();
        }
        let mut failures = Vec::new();
        if record.view.needs_visual_frame()
            || record.view.accessibility().nodes.is_empty()
            || hosted.needs_accessible_frame(&record.view)
        {
            failures.extend(record.show(&mut show));
        } else if record.view.needs_accessibility_update() {
            record.view.update_accessibility();
        }
        let action = request.and_then(|request| {
            let composed = hosted.accessibility_for(&record.view);
            record.accessibility.action(request, &composed)
        });
        match action.map(|targeted| {
            let kind = targeted.request.action.clone();
            let outcome = match targeted.owner {
                TreeOwner::Host => record.view.accessibility_action(targeted.request),
                TreeOwner::Graft(namespace) => {
                    hosted.accessibility_action(namespace, targeted.request)
                }
            };
            (targeted.owner, kind, outcome)
        }) {
            Some((TreeOwner::Host, _, Ok(ActionOutcome::Performed))) => {
                failures.extend(record.show(&mut show));
            }
            Some((TreeOwner::Graft(namespace), action, Ok(ActionOutcome::Performed))) => {
                let host_changed = match action {
                    AccessibilityAction::Focus => {
                        hosted.focus_graft_chain(&mut record.view, namespace)
                    }
                    AccessibilityAction::ScrollIntoView => {
                        hosted.reveal_graft_chain(&mut record.view, namespace)
                    }
                    _ => false,
                };
                if host_changed {
                    failures.extend(record.show(&mut show));
                }
            }
            Some((_, _, Ok(ActionOutcome::Ignored(_)))) | None => {}
            Some((_, _, Err(failure))) => {
                failures.push(AccessibilityFailure::PerformAction(failure));
            }
        }
        let publish = record
            .publish(surface, &hosted, Republish::Always)
            .unwrap_or_else(|failure| {
                failures.push(AccessibilityFailure::Publish(failure));
                None
            });
        AccessibilityOutcome { publish, failures }
    }

    pub fn update_accessibility(&mut self) -> Result<Vec<AccessibilityRequest>, Error> {
        let hosted = self.hosted.clone();
        (self.open_records_mut())
            .filter(|(_, record)| {
                record.lifecycle.is_configured()
                    && (record.view.needs_accessibility_update()
                        || record.accessibility.is_active())
            })
            .filter_map(|(surface, record)| {
                if record.view.needs_accessibility_update() {
                    record.view.update_accessibility();
                }
                record
                    .publish(surface, &hosted, Republish::WhenChanged)
                    .transpose()
            })
            .collect()
    }

    pub fn publish_accessibility(
        &mut self,
        surface: SurfaceId,
    ) -> Result<Option<AccessibilityRequest>, Error> {
        let hosted = self.hosted.clone();
        match self.open_record_mut(surface) {
            Some(record) => record.publish(surface, &hosted, Republish::WhenChanged),
            None => Ok(None),
        }
    }

    #[must_use]
    pub fn window_focus_requests(
        &self,
        focused: impl Fn(SurfaceId) -> bool,
    ) -> Vec<AccessibilityRequest> {
        (self.open_records())
            .map(|(surface, _)| AccessibilityRequest::SetWindowFocus {
                surface,
                focused: focused(surface),
            })
            .collect()
    }
}

impl Record {
    fn show<E>(
        &mut self,
        show: &mut impl FnMut(&mut View, Viewport) -> Result<(), E>,
    ) -> Option<AccessibilityFailure<E>> {
        let viewport = self.viewport();
        let shown = show(&mut self.view, viewport);
        self.view.invalidate();
        shown.err().map(AccessibilityFailure::Show)
    }

    fn publish(
        &mut self,
        surface: SurfaceId,
        hosted: &HostedViews,
        republish: Republish,
    ) -> Result<Option<AccessibilityRequest>, Error> {
        if !self.accessibility.is_active() {
            return Ok(None);
        }
        let signature = hosted.accessibility_signature_for(&self.view);
        let view = &self.view;
        (self.accessibility)
            .publish_with(
                surface,
                signature,
                || hosted.accessibility_for(view),
                republish,
            )
            .map_err(Error::NumberAccessibleNode)
    }
}
