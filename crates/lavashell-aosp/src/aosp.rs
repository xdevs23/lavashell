// SPDX-License-Identifier: GPL-3.0-only

use crate::buffer_importer::HardwareBufferImporter;
use crate::host::{AospError, AospLinks, HostLink};
use crate::native_window::NativeWindow;
use crate::presentation::{AospBackend, AospPresentation};
use crate::streams::AospStreams;
use lavashell_platform::{Capability, Connection, HostFacts, PipelineCacheFile, Platform};
use lavashell_renderer_vulkan::{VulkanBackend, VulkanRenderer};
use lavashell_store::Store;
use std::collections::BTreeSet;
use std::path::PathBuf;
use std::sync::Arc;

pub struct Aosp {
    link: HostLink,
}

pub struct AospSetup {
    pub link: HostLink,
    pub registered: Arc<Store>,
    pub cache_directory: Option<PathBuf>,
}

impl Platform for Aosp {
    type Setup = AospSetup;
    type Error = AospError;
    type Backend = AospBackend;
    type Control = NativeWindow;

    fn connect(
        AospSetup {
            link,
            registered,
            cache_directory,
        }: AospSetup,
    ) -> Result<Connection<Self>, AospError> {
        let backend: AospBackend =
            VulkanBackend::new(AospPresentation, registered, |gpu: &VulkanRenderer| {
                HardwareBufferImporter::new(gpu).map(AospStreams::new)
            });
        let clock = link.start_clock()?;
        let main_screen = link.main_screen();
        Ok(Connection {
            platform: Self { link },
            backend: Some(backend),
            host: HostFacts {
                outputs: vec![main_screen],
                reports_presentation: false,
            },
            clock,
            pipeline_cache: cache_directory.map(PipelineCacheFile::in_directory),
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
