// SPDX-License-Identifier: GPL-3.0-only

use crate::display_frames::DisplayFrames;
use crate::host::{HostLink, NativeWindow};
use crate::ndk_api::Ndk;
use crate::performance_hints::AospFrameWorkHints;
use crate::presentation::AospPresentation;
use lavashell_aosp_host::{AospBackend, AospError, AospLinks, DisplayFrameDelivery, aosp_backend};
use lavashell_platform::{
    CacheDirectory, Capability, Connection, FrameWorkHints, HostFacts, Platform,
};
use lavashell_store::Store;
use std::collections::BTreeSet;
use std::path::PathBuf;
use std::sync::Arc;

pub struct Aosp {
    link: lavashell_aosp_host::HostLink<Ndk>,
}

pub struct AospSetup {
    link: lavashell_aosp_host::HostLink<Ndk>,
    registered: Arc<Store>,
    cache_directory: Option<PathBuf>,
}

pub fn register_drawn_fonts(registered: &mut Store, link: &HostLink) {
    lavashell_draw_fonts::add_source(registered, link.0.drawn_font_families());
}

impl AospSetup {
    #[must_use]
    pub fn new(link: HostLink, registered: Store, cache_directory: Option<PathBuf>) -> Self {
        Self {
            link: link.0,
            registered: Arc::new(registered),
            cache_directory,
        }
    }
}

impl Platform for Aosp {
    type Setup = AospSetup;
    type Error = AospError;
    type Backend = AospBackend<Ndk>;
    type Control = NativeWindow;

    fn connect(
        AospSetup {
            link,
            registered,
            cache_directory,
        }: AospSetup,
    ) -> Result<Connection<Self>, AospError> {
        let backend = aosp_backend(AospPresentation, registered);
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
            cache_directory: cache_directory.map(CacheDirectory::in_directory),
        })
    }

    fn capabilities(&self) -> BTreeSet<Capability> {
        lavashell_aosp_host::HostLink::<Ndk>::capabilities()
    }

    fn frame_work_hints(&self) -> Option<Arc<dyn FrameWorkHints>> {
        Some(Arc::new(AospFrameWorkHints::default()))
    }

    fn serve(self, links: AospLinks<Ndk>) -> Result<(), AospError> {
        let display_frames = (self.link.display_frame_delivery())
            .map(start_display_frames)
            .transpose()?;
        let requests = display_frames.as_ref().map(DisplayFrames::requests);
        self.link.serve(links, requests)
    }
}

fn start_display_frames(delivery: DisplayFrameDelivery<Ndk>) -> Result<DisplayFrames, AospError> {
    let failures = delivery.clone();
    Ok(DisplayFrames::start(
        move |requested, timing| delivery.deliver(requested, timing),
        move |error| failures.fail(error.into()),
    )?)
}
