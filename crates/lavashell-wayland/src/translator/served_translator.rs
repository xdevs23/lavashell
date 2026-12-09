// SPDX-License-Identifier: GPL-3.0-only
use super::requests::Requests;
use super::{PlacedWindow, Translator, Wayland, WaylandReports};
use crate::native::test_surfaces::surface_without_accessibility;
use crate::native::wire_messages::{FakeCompositor, advertised};
use crate::native::{NativeRole, OwnedWlSurface, SurfaceExtensions};
use crate::test_error::TestError;
use crate::{Error, RequestsError, sctk};
use lavashell_actor::{Outlet, Receiver, mailbox};
use lavashell_core::surface::SurfaceId;
use lavashell_platform::{PlatformEvent, PlatformRequest, WindowPlacement, WindowRole};
use sctk::reexports::calloop::EventLoop;
use sctk::reexports::calloop::ping::make_ping;
use sctk::reexports::client::protocol::wl_surface::WlSurface;
use sctk::reexports::client::protocol::{wl_compositor::WlCompositor, wl_shm::WlShm};
use sctk::reexports::protocols::xdg::foreign::zv2::client::zxdg_exporter_v2::ZxdgExporterV2;
use sctk::reexports::protocols::xdg::shell::client::xdg_wm_base::XdgWmBase;
use std::sync::Arc;

pub(super) struct ServedTranslator {
    pub(super) translator: Translator,
    pub(super) view: Receiver<PlatformEvent>,
    _event_loop: EventLoop<'static, Translator>,
    _compositor: FakeCompositor,
}

impl ServedTranslator {
    pub(super) fn connect() -> Result<Self, TestError> {
        let (compositor, globals, queue) = FakeCompositor::advertising(&[
            advertised::<WlCompositor>(),
            advertised::<WlShm>(),
            advertised::<XdgWmBase>(),
            advertised::<ZxdgExporterV2>(),
        ])?;
        let wayland =
            Wayland::bind(compositor.connection.clone(), globals, queue).map_err(Error::from)?;
        let event_loop = EventLoop::try_new()?;
        let (_wake, arrivals) = make_ping()
            .map_err(RequestsError::CreateRequestWake)
            .map_err(Error::from)?;
        let source =
            (event_loop.handle()).insert_source(arrivals, |(), (), _: &mut Translator| {})?;
        let (_no_requests_are_sent, requests) = mailbox::<PlatformRequest>();
        let (sender, view) = mailbox::<PlatformEvent>();
        let clock = Arc::new(wayland.clock);
        let reports = WaylandReports {
            view: sender.outlet(|event| event),
            scheduler: Outlet::new(|_| Ok(())),
            renderer: Outlet::new(|_| Ok(())),
            streams: Outlet::new(|_| Ok(())),
            clock,
        };
        let requests = Requests::new(requests.intake(), source);
        let translator = Translator::new(wayland, reports, requests, event_loop.handle())?;
        Ok(Self {
            translator,
            view,
            _event_loop: event_loop,
            _compositor: compositor,
        })
    }

    pub(super) fn window_role(
        &mut self,
        id: SurfaceId,
    ) -> Result<(WlSurface, NativeRole), TestError> {
        let translator = &mut self.translator;
        let wl = translator.compositor.create_surface(&translator.qh);
        let window = WindowRole {
            title: "notes".to_owned(),
            app_id: "test.app".to_owned(),
            min_size: None,
            placement: WindowPlacement::Windowed,
            draws_decorations: true,
        };
        let (role, _control) = (translator.protocols)
            .window_role(&wl, id, &window, &PlacedWindow::Windowed, &translator.qh)
            .map_err(Error::from)?;
        Ok((wl, role))
    }

    pub(super) fn insert(&mut self, id: SurfaceId, wl: WlSurface, role: NativeRole) {
        let translator = &mut self.translator;
        let extensions =
            SurfaceExtensions::create(&translator.protocols, &wl, &translator.qh, id, false);
        let backend = translator.connection.backend();
        let window = Arc::new(OwnedWlSurface::new(wl, backend));
        let surface = surface_without_accessibility(window, extensions, role);
        translator.surfaces.insert(id, surface);
    }

    pub(super) fn open_window(&mut self, id: SurfaceId) -> Result<(), TestError> {
        let (wl, role) = self.window_role(id)?;
        self.insert(id, wl, role);
        Ok(())
    }
}
