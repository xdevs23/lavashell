// SPDX-License-Identifier: GPL-3.0-only
mod accessibility_mirror;
mod arrival;
mod broken_box;
mod connect_error;
mod connection;
mod detached;
mod link;
mod mirror;
mod refresh;
mod surfaces;
mod tickets;
mod viewport;

pub use connect_error::ConnectError;
pub use detached::{GuestDetached, MalformedAccessibility};

use crate::host_facts::facts_at_graft;
use broken_box::compose_broken_box;
use lavashell_core::geometry::Size;
use lavashell_core::ui::{Modifier, Ui};
use lavashell_hosting_protocol::{AccessibilityRevision, SceneRevision, SurfaceId};
use lavashell_runtime::{HostedView, HostedViews};
use link::{Attachment, GuestLink};
use std::os::unix::net::UnixStream;

pub struct HostedProcess {
    hosted: HostedView,
    link: GuestLink,
}

#[derive(Clone, Copy, Debug)]
pub enum HostedProcessReport<'a> {
    SceneArrived(SceneRevision),
    AccessibilityArrived(AccessibilityRevision),
    SurfaceUpdated(SurfaceId),
    Detached(&'a GuestDetached),
}

impl HostedProcess {
    pub fn connect(
        views: &HostedViews,
        socket: UnixStream,
        observer: impl FnMut(HostedProcessReport<'_>) + 'static,
    ) -> Result<Self, ConnectError> {
        let link = GuestLink::connect(socket, views.exported_surfaces(), Box::new(observer))?;
        let hosted = (views.create_for_process(link.clone())).map_err(ConnectError::Namespace)?;
        Ok(Self { hosted, link })
    }

    pub fn graft(&self, ui: &mut Ui, size: Size, modifier: Modifier) {
        match self.link.attachment() {
            Attachment::Attached => {
                self.link.provide_facts(facts_at_graft(ui));
                self.hosted.graft(ui, size, modifier);
            }
            Attachment::Detached => compose_broken_box(ui, size, modifier),
        }
    }
}
