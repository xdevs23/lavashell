// SPDX-License-Identifier: GPL-3.0-only

use crate::display_frames::DisplayFrames;
use crate::host::{AospError, AospLinks, HostLink};
use crate::native_window::NativeWindow;
use crate::presentation::{AospBackend, AospPresentation};
use crate::streams::AospStreams;
use lavashell_platform::{Capability, Connection, HostFacts, PipelineCacheFile, Platform};
use lavashell_renderer_vulkan::VulkanBackend;
use lavashell_store::Store;
use std::collections::BTreeSet;
use std::path::PathBuf;
use std::sync::Arc;

pub struct Aosp {
    link: HostLink,
}

pub struct AospSetup {
    link: HostLink,
    registered: Arc<Store>,
    cache_directory: Option<PathBuf>,
}

pub fn register_drawn_fonts(registered: &mut Store, link: &HostLink) {
    lavashell_draw_fonts::add_source(registered, link.drawn_font_families());
}

impl AospSetup {
    #[must_use]
    pub fn new(link: HostLink, registered: Store, cache_directory: Option<PathBuf>) -> Self {
        Self {
            link,
            registered: Arc::new(registered),
            cache_directory,
        }
    }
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
            VulkanBackend::new(AospPresentation, registered, AospStreams::new);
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
        let display_frames = self.link.start_display_frames()?;
        let requests = display_frames.as_ref().map(DisplayFrames::requests);
        self.link.serve(links, requests)
    }
}
