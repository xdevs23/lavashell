// SPDX-License-Identifier: GPL-3.0-only
use super::*;
use crate::native::layer::LayerTarget;
use crate::native::test_surfaces::surface_without_accessibility;
use crate::native::wire_messages::test_error::WireTestError;
use crate::native::wire_messages::{FakeCompositor, WireMessage, advertised, string_argument};
use crate::native::{
    NativeRole, NativeSurfaces, OwnedWlSurface, Surface, SurfaceExtensions, SurfaceProtocols,
};
use crate::test_error::TestError;
use crate::translator::{PlacedWindow, Translator};
use crate::{ConnectionError, Error};
use lavashell_core::geometry::Size;
use lavashell_core::panel::{
    AxisPlacement, ContentSize, ExclusiveZone, Extent, LayerLayout, LayerLevel, LayerMargins,
    PanelGeometry,
};
use lavashell_core::units::Dp;
use lavashell_platform::{KeyboardMode, PanelRole, WindowPlacement, WindowRole};
use lavashell_test_fixtures::issued_surface_id;
use sctk::compositor::CompositorState;
use sctk::reexports::client::globals::GlobalList;
use sctk::reexports::client::protocol::wl_compositor::WlCompositor;
use sctk::reexports::client::protocol::wl_surface;
use sctk::reexports::client::{EventQueue, Proxy, delegate_noop};
use sctk::reexports::protocols::xdg::foreign::zv2::client::zxdg_exporter_v2;
use sctk::reexports::protocols::xdg::shell::client::{
    xdg_surface, xdg_toplevel, xdg_wm_base::XdgWmBase,
};
use sctk::reexports::protocols_wlr::layer_shell::v1::client::zwlr_layer_shell_v1::ZwlrLayerShellV1;
use sctk::shell::xdg::XdgSurface;
use std::sync::Arc;

const EXPORT_TOPLEVEL: u16 = zxdg_exporter_v2::REQ_EXPORT_TOPLEVEL_OPCODE;
const UNEXPORT: u16 = zxdg_exported_v2::REQ_DESTROY_OPCODE;
const HANDLE: u16 = zxdg_exported_v2::EVT_HANDLE_OPCODE;
const DESTROY_TOPLEVEL: u16 = xdg_toplevel::REQ_DESTROY_OPCODE;
const DESTROY_SURFACE: u16 = wl_surface::REQ_DESTROY_OPCODE;

#[derive(Default)]
struct ExportedHandles(Vec<(SurfaceId, ExportedWindowIdentifier)>);

impl WindowExportHandler for ExportedHandles {
    fn window_exported(&mut self, surface: SurfaceId, identifier: ExportedWindowIdentifier) {
        self.0.push((surface, identifier));
    }
}

sctk::delegate_dispatch2!(ExportedHandles);

delegate_noop!(ExportedHandles: ignore ZxdgExporterV2);

fn shell_globals() -> [(&'static str, u32); 3] {
    [
        advertised::<WlCompositor>(),
        advertised::<XdgWmBase>(),
        advertised::<ZwlrLayerShellV1>(),
    ]
}

fn object(proxy: &impl Proxy) -> u32 {
    proxy.id().protocol_id()
}

fn exported_object(role: &NativeRole) -> Result<u32, TestError> {
    match role {
        NativeRole::Window {
            export: Some(WindowExport(exported)),
            ..
        } => Ok(object(exported)),
        _ => Err(WireTestError::Missing("the export of the window").into()),
    }
}

fn unexport(exported: u32) -> WireMessage {
    WireMessage::new(exported, UNEXPORT, &[])
}

struct ExportingCompositor {
    compositor: FakeCompositor,
    globals: GlobalList,
    queue: EventQueue<Translator>,
    surface: WlSurface,
    window: SurfaceId,
    other_window: SurfaceId,
}

impl ExportingCompositor {
    fn advertising(globals: &[(&str, u32)]) -> Result<Self, TestError> {
        let (mut compositor, globals, queue) = FakeCompositor::advertising(globals)?;
        let surface = (CompositorState::bind(&globals, &queue.handle()))
            .map_err(ConnectionError::BindCompositor)
            .map_err(Error::from)?
            .create_surface(&queue.handle());
        let _bind_and_surface_are_not_under_test = compositor.flush()?;
        Ok(Self {
            compositor,
            globals,
            queue,
            surface,
            window: issued_surface_id(1)?,
            other_window: issued_surface_id(2)?,
        })
    }

    fn with_exporter() -> Result<Self, TestError> {
        let globals = [
            shell_globals().as_slice(),
            &[advertised::<ZxdgExporterV2>()],
        ]
        .concat();
        Self::advertising(&globals)
    }

    fn protocols(&mut self) -> Result<SurfaceProtocols, TestError> {
        let protocols = SurfaceProtocols::bind(&self.globals, &self.queue.handle());
        let _binds_are_not_under_test = self.compositor.flush()?;
        Ok(protocols)
    }

    fn window_role(
        &mut self,
        protocols: &SurfaceProtocols,
    ) -> Result<(NativeRole, Vec<WireMessage>), TestError> {
        let window = WindowRole {
            title: "notes".to_owned(),
            app_id: "test.app".to_owned(),
            min_size: None,
            placement: WindowPlacement::Windowed,
            draws_decorations: true,
        };
        let qh = self.queue.handle();
        let placed = PlacedWindow::Windowed;
        let (role, _control) =
            (protocols.window_role(&self.surface, self.window, &window, &placed, &qh))
                .map_err(Error::from)?;
        Ok((role, self.compositor.flush()?))
    }

    fn panel_role(&mut self, protocols: &SurfaceProtocols) -> Result<Vec<WireMessage>, TestError> {
        let layout = LayerLayout {
            margins: LayerMargins::default(),
            horizontal: AxisPlacement::Fill,
            vertical: AxisPlacement::Start(Extent::Content),
            exclusive_zone: ExclusiveZone::LayerExtent,
        };
        let content = ContentSize::try_from(Size::new(Dp::new(0.0), Dp::new(24.0)))?;
        let panel = PanelRole {
            output: None,
            level: LayerLevel::Top,
            namespace: "bar".to_owned(),
            geometry: PanelGeometry::of(layout, content),
            keyboard: KeyboardMode::Off,
        };
        let target = LayerTarget {
            surface: self.window,
            wl: &self.surface,
            output: None,
        };
        let (_role, _control) =
            (protocols.panel_role(&target, &panel, &self.queue.handle())).map_err(Error::from)?;
        self.compositor.flush()
    }

    fn native_surface(&self, role: NativeRole) -> Surface {
        let backend = self.compositor.connection.backend();
        surface_without_accessibility(
            Arc::new(OwnedWlSurface::new(self.surface.clone(), backend)),
            SurfaceExtensions {
                viewport: None,
                fractional: None,
                background: None,
            },
            role,
        )
    }

    fn handle_queue(&mut self) -> Result<(EventQueue<ExportedHandles>, ZxdgExporterV2), TestError> {
        let queue = self.compositor.connection.new_event_queue();
        let exporter = (self.globals)
            .bind(&queue.handle(), 1..=1, ())
            .map_err(WireTestError::from)?;
        let _bind_is_not_under_test = self.compositor.flush()?;
        Ok((queue, exporter))
    }

    fn export(
        &mut self,
        exporter: &ZxdgExporterV2,
        queue: &EventQueue<ExportedHandles>,
        surface: SurfaceId,
    ) -> Result<(WindowExport, u32), TestError> {
        let export = WindowExport::create(exporter, &self.surface, &queue.handle(), surface);
        let export_id = object(&export.0);
        assert_eq!(
            self.compositor.flush()?,
            [WireMessage::new(
                object(exporter),
                EXPORT_TOPLEVEL,
                &[export_id, object(&self.surface)]
            )]
        );
        Ok((export, export_id))
    }

    fn send_handle(&mut self, export_id: u32, handle: &str) -> Result<(), TestError> {
        (self.compositor).send_event(export_id, HANDLE, &string_argument(handle)?)
    }
}

fn dispatch(
    queue: &mut EventQueue<ExportedHandles>,
) -> Result<Vec<(SurfaceId, String)>, TestError> {
    let mut handles = ExportedHandles::default();
    let _dispatched = queue
        .blocking_dispatch(&mut handles)
        .map_err(WireTestError::from)?;
    Ok((handles.0.into_iter())
        .map(|(surface, identifier)| (surface, identifier.as_str().to_owned()))
        .collect())
}

#[test]
fn a_window_is_exported_once_its_toplevel_role_is_assigned() -> Result<(), TestError> {
    let mut compositor = ExportingCompositor::with_exporter()?;
    let protocols = compositor.protocols()?;
    let exporter = (protocols.exporter.as_ref())
        .map(object)
        .ok_or(WireTestError::Missing("the exporter"))?;
    let (role, sent) = compositor.window_role(&protocols)?;
    let NativeRole::Window { window, .. } = &role else {
        return Err(WireTestError::Missing("the toplevel role").into());
    };
    let xdg_surface = object(window.xdg_surface());
    let export = [exported_object(&role)?, object(&compositor.surface)];
    let position = |object, opcode| {
        (sent.iter()).position(|message| (message.object, message.opcode) == (object, opcode))
    };
    let toplevel_at = position(xdg_surface, xdg_surface::REQ_GET_TOPLEVEL_OPCODE);
    let export_at = position(exporter, EXPORT_TOPLEVEL);
    assert!(toplevel_at.is_some());
    assert!(export_at > toplevel_at);
    assert!(sent.contains(&WireMessage::new(exporter, EXPORT_TOPLEVEL, &export)));
    Ok(())
}

#[test]
fn a_window_on_a_compositor_without_an_exporter_is_created_unexported() -> Result<(), TestError> {
    let mut compositor = ExportingCompositor::advertising(&shell_globals())?;
    let protocols = compositor.protocols()?;
    assert!(protocols.exporter.is_none());
    let (role, sent) = compositor.window_role(&protocols)?;
    assert!(matches!(role, NativeRole::Window { export: None, .. }));
    assert_ne!(sent, []);
    Ok(())
}

#[test]
fn a_layer_surface_is_not_exported() -> Result<(), TestError> {
    let mut compositor = ExportingCompositor::with_exporter()?;
    let protocols = compositor.protocols()?;
    let exporter = (protocols.exporter.as_ref())
        .map(object)
        .ok_or(WireTestError::Missing("the exporter"))?;
    let sent = compositor.panel_role(&protocols)?;
    assert_ne!(sent, []);
    assert!(sent.iter().all(|message| message.object != exporter));
    Ok(())
}

#[test]
fn a_handle_sent_for_the_export_names_the_window_by_its_portal_identifier() -> Result<(), TestError>
{
    let mut compositor = ExportingCompositor::with_exporter()?;
    let (mut queue, exporter) = compositor.handle_queue()?;
    let (_export, export_id) = compositor.export(&exporter, &queue, compositor.window)?;
    compositor.send_handle(export_id, "abc123")?;
    assert_eq!(
        dispatch(&mut queue)?,
        [(compositor.window, "wayland:abc123".to_owned())]
    );
    Ok(())
}

#[test]
fn an_empty_handle_names_no_window() -> Result<(), TestError> {
    let mut compositor = ExportingCompositor::with_exporter()?;
    let (mut queue, exporter) = compositor.handle_queue()?;
    let (_empty, empty_id) = compositor.export(&exporter, &queue, compositor.window)?;
    let (_named, named_id) = compositor.export(&exporter, &queue, compositor.other_window)?;
    compositor.send_handle(empty_id, "")?;
    compositor.send_handle(named_id, "abc123")?;
    assert_eq!(
        dispatch(&mut queue)?,
        [(compositor.other_window, "wayland:abc123".to_owned())]
    );
    Ok(())
}

#[test]
fn a_dropped_export_is_revoked_and_a_handle_arriving_after_it_names_no_window()
-> Result<(), TestError> {
    let mut compositor = ExportingCompositor::with_exporter()?;
    let (mut queue, exporter) = compositor.handle_queue()?;
    let (dropped, revoked_id) = compositor.export(&exporter, &queue, compositor.window)?;
    let (_kept, export_id) = compositor.export(&exporter, &queue, compositor.other_window)?;
    drop(dropped);
    assert_eq!(compositor.compositor.flush()?, [unexport(revoked_id)]);
    compositor.send_handle(revoked_id, "abc123")?;
    compositor.send_handle(export_id, "c0ffee")?;
    let named = [(compositor.other_window, "wayland:c0ffee".to_owned())];
    assert_eq!(dispatch(&mut queue)?, named);
    Ok(())
}

#[test]
fn a_retired_window_revokes_its_export_before_its_release() -> Result<(), TestError> {
    let mut compositor = ExportingCompositor::with_exporter()?;
    let protocols = compositor.protocols()?;
    let (role, _sent) = compositor.window_role(&protocols)?;
    let exported = exported_object(&role)?;
    let mut surfaces = NativeSurfaces::default();
    surfaces.insert(compositor.window, compositor.native_surface(role));
    surfaces.retire(compositor.window);
    assert_eq!(
        compositor.compositor.flush_object(exported)?,
        [unexport(exported)]
    );
    drop(surfaces.release(compositor.window));
    assert_eq!(compositor.compositor.flush_object(exported)?, []);
    Ok(())
}

#[test]
fn a_window_dropped_while_live_revokes_its_export_before_destroying_its_toplevel_and_surface()
-> Result<(), TestError> {
    let mut compositor = ExportingCompositor::with_exporter()?;
    let protocols = compositor.protocols()?;
    let (role, _sent) = compositor.window_role(&protocols)?;
    let exported = exported_object(&role)?;
    let NativeRole::Window { window, .. } = &role else {
        return Err(WireTestError::Missing("the toplevel role").into());
    };
    let destroyed = [
        unexport(exported),
        WireMessage::new(object(window.xdg_toplevel()), DESTROY_TOPLEVEL, &[]),
        WireMessage::new(object(&compositor.surface), DESTROY_SURFACE, &[]),
    ];
    let mut surfaces = NativeSurfaces::default();
    surfaces.insert(compositor.window, compositor.native_surface(role));
    surfaces.clear();
    let sent = compositor.compositor.flush()?;
    let order = destroyed.map(|message| sent.iter().position(|sent| *sent == message));
    assert!(order.iter().all(Option::is_some));
    assert!(order.is_sorted());
    Ok(())
}
