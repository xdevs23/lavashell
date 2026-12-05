// SPDX-License-Identifier: GPL-3.0-only
use super::test_error::LayerTestError;
use super::*;
use crate::Error;
use crate::focus_grab::protocol::hyprland_focus_grab_manager_v1::HyprlandFocusGrabManagerV1;
use crate::focus_grab::protocol::hyprland_focus_grab_v1::HyprlandFocusGrabV1;
use crate::native::SurfaceExtensions;
use crate::native::control::{Control, RoleControl, SurfaceObjects};
use crate::native::focus_grab::Grabs;
use crate::native::owned_wl_surface::OwnedWlSurface;
use crate::native::wire_messages::test_error::WireTestError;
use crate::native::wire_messages::{FakeCompositor, WireMessage, advertised};
use crate::sctk;
use crate::test_error::TestError;
use lavashell_core::geometry::Size;
use lavashell_core::panel::{
    AxisPlacement, ContentSize, ExclusiveZone, Extent, LayerLayout, LayerMargins,
};
use lavashell_platform::{CommitOutcome, FocusGrabEvent, FocusGrabRequest, SurfaceControl};
use lavashell_test_fixtures::issued_surface_id;
use sctk::reexports::client::globals::GlobalList;
use sctk::reexports::client::protocol::wl_compositor;
use sctk::reexports::protocols::wp::viewporter::client::wp_viewport::WpViewport;
use sctk::reexports::protocols::wp::viewporter::client::wp_viewporter::WpViewporter;
use std::sync::Arc;

pub(super) fn top_bar(content: Size) -> Result<PanelGeometry, TestError> {
    let layout = LayerLayout {
        margins: LayerMargins::default(),
        horizontal: AxisPlacement::Fill,
        vertical: AxisPlacement::Start(Extent::Content),
        exclusive_zone: ExclusiveZone::LayerExtent,
    };
    Ok(PanelGeometry::of(layout, ContentSize::try_from(content)?))
}

pub(in crate::native) struct LayerClient {
    pub(super) compositor: FakeCompositor,
    qh: QueueHandle<Translator>,
    pub(super) surface: wl_surface::WlSurface,
    pub(super) surface_id: SurfaceId,
    shell: ZwlrLayerShellV1,
    pub(super) manager: HyprlandFocusGrabManagerV1,
    wl_compositor: wl_compositor::WlCompositor,
    client_qh: QueueHandle<wire_tests::Client>,
    pub(super) control: Option<Control>,
    grabs: Grabs,
    globals: GlobalList,
    viewport: Option<WpViewport>,
}

impl LayerClient {
    pub(in crate::native) fn new(version: u32) -> Result<Self, TestError> {
        let (compositor, globals, _queue_of_the_registry) = FakeCompositor::advertising(&[
            advertised::<wl_compositor::WlCompositor>(),
            (ZwlrLayerShellV1::interface().name, version),
            advertised::<HyprlandFocusGrabManagerV1>(),
            advertised::<WpViewporter>(),
        ])?;
        let connection = &compositor.connection;
        let qh = connection.new_event_queue::<Translator>().handle();
        let client_qh = connection.new_event_queue::<wire_tests::Client>().handle();
        let wl_compositor: wl_compositor::WlCompositor =
            (globals.bind(&client_qh, 4..=4, ())).map_err(WireTestError::from)?;
        let shell = (globals.bind(&qh, version..=version, ())).map_err(WireTestError::from)?;
        let manager: HyprlandFocusGrabManagerV1 =
            (globals.bind(&qh, 1..=1, ())).map_err(WireTestError::from)?;
        let surface = wl_compositor.create_surface(&client_qh, ());
        Ok(Self {
            compositor,
            qh,
            surface,
            surface_id: issued_surface_id(0)?,
            shell,
            grabs: Grabs::new(manager.clone()),
            manager,
            wl_compositor,
            client_qh,
            control: None,
            globals,
            viewport: None,
        })
    }

    pub(super) fn add_viewport(&mut self) -> Result<WpViewport, TestError> {
        let viewporter: WpViewporter =
            (self.globals.bind(&self.qh, 1..=1, ())).map_err(WireTestError::from)?;
        let viewport = viewporter.get_viewport(&self.surface, &self.qh, ());
        self.viewport = Some(viewport.clone());
        Ok(viewport)
    }

    pub(super) fn layer(
        &mut self,
        geometry: PanelGeometry,
        keyboard: KeyboardMode,
    ) -> Result<ZwlrLayerSurfaceV1, TestError> {
        let layout = ProtocolLayout::new(geometry)?;
        let panel = PanelRole {
            output: None,
            level: LayerLevel::Top,
            namespace: "wire".to_owned(),
            geometry,
            keyboard,
        };
        let target = LayerTarget {
            surface: self.surface_id,
            wl: &self.surface,
            output: None,
        };
        let proxy = create(&self.shell, &target, &panel, &self.qh);
        let objects = SurfaceObjects {
            connection: self.compositor.connection.clone(),
            wl: self.surface.clone(),
            viewport: self.viewport.clone(),
            presentation: None,
            compositor: self.wl_compositor.clone(),
            background: None,
            role_control: RoleControl::Layer(LayerControl::new(proxy.clone(), layout)),
        };
        let control = Control::new(
            self.surface_id,
            objects,
            role_state(geometry),
            self.qh.clone(),
        );
        self.control = Some(control);
        send_initial_state(&proxy, layout, keyboard);
        Ok(proxy)
    }

    pub(in crate::native) fn native_surface(&mut self) -> Result<(Surface, u32), TestError> {
        let layer = self.layer(top_bar(Size::ZERO)?, KeyboardMode::Off)?;
        let role = layer.id().protocol_id();
        let backend = self.compositor.connection.backend();
        let surface = Surface {
            accessibility: None,
            extensions: SurfaceExtensions {
                viewport: None,
                fractional: None,
                background: None,
            },
            role: NativeRole::Layer(layer),
            window: Arc::new(OwnedWlSurface::new(self.surface.clone(), backend)),
        };
        Ok((surface, role))
    }

    pub(super) fn commit_state(
        &mut self,
        state: &SurfaceState,
    ) -> Result<CommitOutcome, TestError> {
        let control = self.control.as_mut().ok_or(LayerTestError::NoLayer)?;
        Ok(control.commit_state(state)?)
    }

    pub(in crate::native) fn flush(&mut self) -> Result<Vec<WireMessage>, TestError> {
        self.compositor.flush()
    }

    pub(super) fn flush_object(&mut self, object: u32) -> Result<Vec<WireMessage>, TestError> {
        self.compositor.flush_object(object)
    }

    pub(super) fn execute(
        &mut self,
        request: FocusGrabRequest,
    ) -> Result<Vec<WireMessage>, TestError> {
        let surface = &self.surface;
        self.grabs
            .execute(request, &self.qh, |_| Some(surface))
            .map_err(Error::from)?;
        self.flush()
    }

    pub(super) fn clear_focus(&mut self) -> FocusGrabEvent {
        self.grabs.release_and_report_cleared(self.surface_id)
    }

    pub(super) fn clear_other_grab(&mut self) -> (HyprlandFocusGrabV1, Option<FocusGrabEvent>) {
        let other = self.manager.create_grab(&self.qh, self.surface_id);
        let cleared = self.grabs.release_if_cleared_by(self.surface_id, &other);
        (other, cleared)
    }

    pub(super) fn replace_surface(&mut self) {
        self.surface.destroy();
        self.surface = self.wl_compositor.create_surface(&self.client_qh, ());
    }
}
