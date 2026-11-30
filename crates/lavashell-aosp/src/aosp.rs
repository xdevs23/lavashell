// SPDX-License-Identifier: GPL-3.0-only

use crate::buffer_importer::HardwareBufferImporter;
use crate::host::{AospError, AospLinks, HostLink};
use crate::native_window::NativeWindow;
use crate::output::DISPLAY;
use crate::presentation::{AospBackend, AospPresentation};
use crate::streams::AospStreams;
use lavashell_platform::{Capability, Connection, HostFacts, Platform};
use lavashell_renderer_vulkan::{VulkanBackend, VulkanRenderer};
use lavashell_store::Store;
use std::collections::BTreeSet;
use std::sync::Arc;

pub struct Aosp {
    link: HostLink,
}

pub struct AospSetup {
    pub link: HostLink,
    pub registered: Arc<Store>,
}

impl Platform for Aosp {
    type Setup = AospSetup;
    type Error = AospError;
    type Backend = AospBackend;
    type Control = NativeWindow;

    fn connect(AospSetup { link, registered }: AospSetup) -> Result<Connection<Self>, AospError> {
        let backend: AospBackend =
            VulkanBackend::new(AospPresentation, registered, |gpu: &VulkanRenderer| {
                HardwareBufferImporter::new(gpu).map(AospStreams::new)
            });
        let clock = link.clock();
        Ok(Connection {
            platform: Self { link },
            backend: Some(backend),
            host: HostFacts {
                outputs: vec![DISPLAY],
                reports_presentation: false,
            },
            clock,
        })
    }

    fn capabilities(&self) -> BTreeSet<Capability> {
        BTreeSet::new()
    }

    fn serve(self, links: AospLinks) -> Result<(), AospError> {
        let _display_frames = self.link.start_display_frames()?;
        self.link.serve(links)
    }
}
