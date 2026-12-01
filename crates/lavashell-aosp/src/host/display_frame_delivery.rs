// SPDX-License-Identifier: GPL-3.0-only
use super::HostMessage;
use lavashell_core::surface::SurfaceId;
use std::collections::BTreeSet;
use std::sync::mpsc;

pub(crate) struct DisplayFrameDelivery(pub(super) mpsc::Sender<HostMessage>);

impl DisplayFrameDelivery {
    pub(crate) fn deliver(&self, requested: BTreeSet<SurfaceId>) {
        let _ended_run_reads_nothing = self.0.send(HostMessage::DisplayFrame(requested));
    }
}
