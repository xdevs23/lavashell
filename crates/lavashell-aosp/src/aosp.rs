// SPDX-License-Identifier: GPL-3.0-only

use crate::buffer_importer::HardwareBufferImporter;
use crate::host::{AospError, AospLinks, HostLink};
use crate::native_window::NativeWindow;
use crate::output::DISPLAY;
use crate::presentation::{AospBackend, AospPresentation};
use crate::streams::AospStreams;
use lavashell_platform::{Capability, Connection, HostFacts, Platform};
use lavashell_renderer_vulkan::{VulkanBackend, VulkanRenderer};
use std::collections::BTreeSet;

pub struct Aosp {
    link: HostLink,
}

impl Platform for Aosp {
    type Setup = HostLink;
    type Error = AospError;
    type Backend = AospBackend;
    type Control = NativeWindow;

    fn connect(link: HostLink) -> Result<Connection<Self>, AospError> {
        let backend: AospBackend = VulkanBackend::new(AospPresentation, |gpu: &VulkanRenderer| {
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
