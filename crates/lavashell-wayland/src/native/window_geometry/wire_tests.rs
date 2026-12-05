// SPDX-License-Identifier: GPL-3.0-only
use super::WindowGeometryControl;
use crate::native::control::{Control, ControlError, RoleControl, SurfaceObjects};
use crate::native::wire_messages::{FakeCompositor, WireMessage};
use crate::sctk;
use crate::test_error::TestError;
use crate::translator::Translator;
use lavashell_core::prelude::{
    Density, Dp, DpExt, FrameTime, PixelScale, Rect, ScaledViewport, Size, Viewport,
};
use lavashell_core::surface::{SurfaceChange, SurfaceState};
use lavashell_platform::{CommitOutcome, FrameOutcome, PresentFrame, SurfaceControl};
use lavashell_test_fixtures::issued_surface_id;
use sctk::reexports::client::protocol::{wl_compositor, wl_registry, wl_surface};
use sctk::reexports::client::{Proxy, delegate_noop};
use sctk::reexports::protocols::xdg::shell::client::{xdg_surface, xdg_wm_base};

const SET_WINDOW_GEOMETRY: u16 = xdg_surface::REQ_SET_WINDOW_GEOMETRY_OPCODE;
const FRAME: u16 = wl_surface::REQ_FRAME_OPCODE;
const COMMIT: u16 = wl_surface::REQ_COMMIT_OPCODE;
const SURFACE_SIZE: Size = Size::new(Dp::new(656.0), Dp::new(376.0));

struct Client;

delegate_noop!(Client: ignore wl_registry::WlRegistry);

delegate_noop!(Client: ignore wl_compositor::WlCompositor);

delegate_noop!(Client: ignore wl_surface::WlSurface);

delegate_noop!(Client: ignore xdg_wm_base::XdgWmBase);

delegate_noop!(Client: ignore xdg_surface::XdgSurface);

struct WindowClient {
    compositor: FakeCompositor,
    control: Control,
    surface: u32,
    xdg_surface: u32,
}

impl WindowClient {
    fn new() -> Result<Self, TestError> {
        let mut compositor = FakeCompositor::new()?;
        let connection = compositor.connection.clone();
        let qh = connection.new_event_queue::<Translator>().handle();
        let client_qh = connection.new_event_queue::<Client>().handle();
        let registry = connection.display().get_registry(&client_qh, ());
        let wl_compositor =
            registry.bind::<wl_compositor::WlCompositor, _, _>(1, 4, &client_qh, ());
        let wm_base = registry.bind::<xdg_wm_base::XdgWmBase, _, _>(2, 6, &client_qh, ());
        let wl = wl_compositor.create_surface(&client_qh, ());
        let xdg_surface = wm_base.get_xdg_surface(&wl, &client_qh, ());
        assert_ne!(compositor.flush()?, []);
        let (surface, xdg) = (wl.id().protocol_id(), xdg_surface.id().protocol_id());
        let objects = SurfaceObjects {
            connection,
            wl,
            viewport: None,
            presentation: None,
            compositor: wl_compositor,
            background: None,
            role_control: RoleControl::Window(WindowGeometryControl::new(xdg_surface)),
        };
        let control = Control::new(issued_surface_id(0)?, objects, SurfaceState::default(), qh);
        Ok(Self {
            compositor,
            control,
            surface,
            xdg_surface: xdg,
        })
    }

    fn present(&mut self, state: &SurfaceState) -> Result<Vec<WireMessage>, TestError> {
        let frame = frame_holding(state);
        self.control.prepare(&frame)?;
        self.control.before_present(&frame);
        self.control.after_present(FrameOutcome::Shown);
        self.compositor.flush()
    }

    fn set_window_geometry(&self, x: u32, y: u32, width: u32, height: u32) -> WireMessage {
        let arguments = [x, y, width, height];
        WireMessage::new(self.xdg_surface, SET_WINDOW_GEOMETRY, &arguments)
    }

    fn window_geometry_requests(&self, sent: Vec<WireMessage>) -> Vec<WireMessage> {
        (sent.into_iter())
            .filter(|message| message.object == self.xdg_surface)
            .collect()
    }
}

fn frame_holding(state: &SurfaceState) -> PresentFrame<'_> {
    PresentFrame {
        time: FrameTime::default(),
        scaled_viewport: ScaledViewport {
            viewport: Viewport::new(SURFACE_SIZE, Density::ONE),
            scale: PixelScale::SQUARE,
        },
        present_at: None,
        state,
    }
}

fn holding(bounds: Rect) -> SurfaceState {
    let mut state = SurfaceState::default();
    state.apply(SurfaceChange::WindowGeometry(bounds));
    state
}

fn inside_margin() -> Rect {
    Rect::new(8.dp(), 8.dp(), 640.dp(), 360.dp())
}

#[test]
fn the_window_geometry_of_a_frame_is_sent_before_its_frame_request_and_only_once()
-> Result<(), TestError> {
    let mut client = WindowClient::new()?;
    let state = holding(inside_margin());
    let sent = client.present(&state)?;
    let order: Vec<_> = (sent.iter())
        .map(|message| (message.object, message.opcode))
        .filter(|&(object, opcode)| {
            (object, opcode) == (client.xdg_surface, SET_WINDOW_GEOMETRY)
                || (object, opcode) == (client.surface, FRAME)
        })
        .collect();
    assert_eq!(
        order,
        vec![
            (client.xdg_surface, SET_WINDOW_GEOMETRY),
            (client.surface, FRAME)
        ]
    );
    assert!(sent.contains(&client.set_window_geometry(8, 8, 640, 360)));
    let again = client.present(&state)?;
    assert_eq!(client.window_geometry_requests(again), []);
    assert_eq!(
        client.control.commit_state(&state)?,
        CommitOutcome::Committed
    );
    let committed = client.compositor.flush()?;
    assert_eq!(
        committed,
        vec![WireMessage::new(client.surface, COMMIT, &[])]
    );
    Ok(())
}

#[test]
fn the_whole_surface_becomes_the_window_geometry_once_the_window_drops_its_margin()
-> Result<(), TestError> {
    let mut client = WindowClient::new()?;
    let floating = client.present(&holding(inside_margin()))?;
    assert_eq!(
        client.window_geometry_requests(floating),
        [client.set_window_geometry(8, 8, 640, 360)]
    );
    let maximized = client.present(&holding(Rect::from_size(SURFACE_SIZE)))?;
    assert_eq!(
        client.window_geometry_requests(maximized),
        [client.set_window_geometry(0, 0, 656, 376)]
    );
    Ok(())
}

#[test]
fn a_window_geometry_committed_without_a_frame_is_sent_before_the_commit() -> Result<(), TestError>
{
    let mut client = WindowClient::new()?;
    let outcome = client.control.commit_state(&holding(inside_margin()))?;
    assert_eq!(outcome, CommitOutcome::Committed);
    assert_eq!(
        client.compositor.flush()?,
        vec![
            client.set_window_geometry(8, 8, 640, 360),
            WireMessage::new(client.surface, COMMIT, &[])
        ]
    );
    Ok(())
}

#[test]
fn the_window_geometry_spans_the_logical_pixels_its_rounded_edges_enclose() -> Result<(), TestError>
{
    let mut client = WindowClient::new()?;
    let fractional = Rect::new(Dp::new(7.6), Dp::new(8.4), Dp::new(640.2), Dp::new(359.8));
    let sent = client.present(&holding(fractional))?;
    assert_eq!(
        client.window_geometry_requests(sent),
        [client.set_window_geometry(8, 8, 640, 360)]
    );
    Ok(())
}

#[test]
fn a_window_geometry_narrower_than_a_logical_pixel_spans_the_pixels_it_touches()
-> Result<(), TestError> {
    let mut client = WindowClient::new()?;
    let sliver = Rect::new(Dp::new(10.6), 4.dp(), Dp::new(0.3), Dp::new(0.2));
    let sent = client.present(&holding(sliver))?;
    assert_eq!(
        client.window_geometry_requests(sent),
        [client.set_window_geometry(10, 4, 1, 1)]
    );
    Ok(())
}

fn assert_refused_without_a_request(bounds: Rect) -> Result<(), TestError> {
    let mut client = WindowClient::new()?;
    let refused = client.control.prepare(&frame_holding(&holding(bounds)));
    assert!(matches!(refused, Err(ControlError::WindowGeometry(rect)) if rect == bounds));
    let sent = client.compositor.flush()?;
    assert_eq!(client.window_geometry_requests(sent), []);
    Ok(())
}

#[test]
fn an_empty_window_geometry_is_refused() -> Result<(), TestError> {
    assert_refused_without_a_request(Rect::new(4.dp(), 4.dp(), Dp::ZERO, 10.dp()))
}

#[test]
fn an_empty_window_geometry_at_a_fractional_origin_is_refused() -> Result<(), TestError> {
    assert_refused_without_a_request(Rect::new(Dp::new(10.5), 4.dp(), Dp::ZERO, 10.dp()))
}

#[test]
fn a_window_geometry_of_negative_width_is_refused() -> Result<(), TestError> {
    assert_refused_without_a_request(Rect::new(Dp::new(10.6), 4.dp(), Dp::new(-0.3), 10.dp()))
}

#[test]
fn a_window_geometry_without_a_finite_edge_is_refused() {
    let unbounded = Rect::new(Dp::ZERO, Dp::ZERO, Dp::INFINITY, 10.dp());
    let refused = WindowGeometryControl::request(&SurfaceChange::WindowGeometry(unbounded));
    assert!(matches!(refused, Err(ControlError::WindowGeometry(rect)) if rect == unbounded));
}

#[test]
fn a_window_geometry_beyond_the_protocol_range_is_refused() {
    let beyond = Rect::new(
        Dp::ZERO,
        Dp::ZERO,
        Dp::new(f64::from(i32::MAX) * 2.0),
        10.dp(),
    );
    let refused = WindowGeometryControl::request(&SurfaceChange::WindowGeometry(beyond));
    assert!(matches!(refused, Err(ControlError::WindowGeometry(rect)) if rect == beyond));
}
