// SPDX-License-Identifier: GPL-3.0-only
use super::{AospError, HostMessage};
use crate::native_api::NativeApi;
use lavashell_core::surface::SurfaceId;
use lavashell_platform::DisplayFrameTiming;
use std::collections::BTreeSet;
use std::sync::mpsc;

pub struct DisplayFrameDelivery<P: NativeApi>(pub(super) mpsc::Sender<HostMessage<P>>);

impl<P: NativeApi> Clone for DisplayFrameDelivery<P> {
    fn clone(&self) -> Self {
        Self(self.0.clone())
    }
}

impl<P: NativeApi> DisplayFrameDelivery<P> {
    pub fn deliver(&self, requested: BTreeSet<SurfaceId>, timing: Option<DisplayFrameTiming>) {
        self.send(HostMessage::DisplayFrame { requested, timing });
    }

    pub fn fail(&self, error: AospError) {
        self.send(HostMessage::Failed(error));
    }

    fn send(&self, message: HostMessage<P>) {
        let _ended_run_reads_nothing = self.0.send(message);
    }
}
