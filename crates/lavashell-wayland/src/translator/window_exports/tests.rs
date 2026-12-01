// SPDX-License-Identifier: GPL-3.0-only
use super::*;
use crate::native::wire_messages::{FakeCompositor, advertised};
use crate::native::{NativeRole, OwnedWlSurface, Surface, SurfaceExtensions};
use crate::test_error::TestError;
use crate::translator::requests::Requests;
use crate::translator::{PlacedWindow, Wayland, WaylandLinks};
use crate::{Error, RequestsError, sctk};
use lavashell_actor::{Receiver, mailbox};
use lavashell_platform::{
    PlatformEvent, PlatformRequest, SurfaceRequest, WindowPlacement, WindowRole,
};
use sctk::reexports::calloop::EventLoop;
use sctk::reexports::calloop::ping::make_ping;
use sctk::reexports::client::protocol::{wl_compositor::WlCompositor, wl_shm::WlShm};
use sctk::reexports::protocols::xdg::foreign::zv2::client::zxdg_exporter_v2::ZxdgExporterV2;
use sctk::reexports::protocols::xdg::shell::client::xdg_wm_base::XdgWmBase;
use std::sync::Arc;

const WINDOW: SurfaceId = SurfaceId::numbered(1);
const UNKNOWN: SurfaceId = SurfaceId::numbered(2);

struct ServedTranslator {
    translator: Translator,
    view: Receiver<PlatformEvent>,
    _event_loop: EventLoop<'static, Translator>,
    _compositor: FakeCompositor,
}

impl ServedTranslator {
    fn connect() -> Result<Self, TestError> {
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
        let mut links = WaylandLinks::discarding_reports();
        links.reports.view = sender.outlet(|event| event);
        let requests = Requests::new(requests.intake(), source);
        let translator = Translator::new(wayland, links.reports, requests, event_loop.handle())?;
        Ok(Self {
            translator,
            view,
            _event_loop: event_loop,
            _compositor: compositor,
        })
    }

    fn open_window(&mut self) -> Result<(), TestError> {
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
            .window_role(
                &wl,
                WINDOW,
                &window,
                &PlacedWindow::Windowed,
                &translator.qh,
            )
            .map_err(Error::from)?;
        assert!(matches!(
            role,
            NativeRole::Window {
                export: Some(_),
                ..
            }
        ));
        let extensions =
            SurfaceExtensions::create(&translator.protocols, &wl, &translator.qh, WINDOW, false);
        let backend = translator.connection.backend();
        let window = Arc::new(OwnedWlSurface::new(wl, backend));
        let surface = Surface::without_accessibility(window, extensions, role);
        translator.surfaces.insert(WINDOW, surface);
        Ok(())
    }

    fn exported_windows(&self) -> Result<Vec<(SurfaceId, ExportedWindowIdentifier)>, TestError> {
        Ok((self.view.take_arrived()?.into_iter())
            .filter_map(|event| match event {
                PlatformEvent::Surface(surface, SurfaceEvent::WindowExported(identifier)) => {
                    Some((surface, identifier))
                }
                _ => None,
            })
            .collect())
    }
}

#[test]
fn an_identifier_exported_for_a_live_window_reaches_the_view() -> Result<(), TestError> {
    let mut served = ServedTranslator::connect()?;
    served.open_window()?;
    let identifier = ExportedWindowIdentifier::wayland("abc123")?;
    served
        .translator
        .window_exported(WINDOW, identifier.clone());
    assert_eq!(served.exported_windows()?, [(WINDOW, identifier)]);
    Ok(())
}

#[test]
fn an_identifier_exported_for_a_retired_or_unknown_surface_is_dropped() -> Result<(), TestError> {
    let mut served = ServedTranslator::connect()?;
    served.open_window()?;
    let destroy = PlatformRequest::Surface(SurfaceRequest::Destroy(WINDOW));
    served.translator.execute(destroy)?;
    let identifier = ExportedWindowIdentifier::wayland("abc123")?;
    served
        .translator
        .window_exported(WINDOW, identifier.clone());
    served.translator.window_exported(UNKNOWN, identifier);
    assert_eq!(served.exported_windows()?, []);
    Ok(())
}
