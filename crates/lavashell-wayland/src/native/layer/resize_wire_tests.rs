// SPDX-License-Identifier: GPL-3.0-only
use super::test_error::LayerTestError;
use super::*;
use crate::native::control::Control;
use crate::native::wire_messages::WireMessage;
use crate::native::wire_messages::test_error::WireTestError;
use crate::test_error::TestError;
use lavashell_core::panel::{
    AxisPlacement, ContentSize, ExclusiveZone, Extent, LayerLayout, LayerMargins,
};
use lavashell_core::prelude::{
    Density, DpExt, FrameTime, PixelScale, ScaledViewport, Size, Viewport,
};
use lavashell_core::units::FiniteDp;
use lavashell_platform::{CommitOutcome, FrameOutcome, PresentFrame, SurfaceControl};
use layer_client::LayerClient;
use sctk::reexports::client::protocol::wl_display;
use sctk::reexports::protocols::wp::viewporter::client::wp_viewport;
use zwlr_layer_surface_v1::Anchor;

const SET_DESTINATION: u16 = wp_viewport::REQ_SET_DESTINATION_OPCODE;
const SET_BUFFER_SCALE: u16 = wl_surface::REQ_SET_BUFFER_SCALE_OPCODE;
const SET_SIZE: u16 = zwlr_layer_surface_v1::REQ_SET_SIZE_OPCODE;
const SET_ANCHOR: u16 = zwlr_layer_surface_v1::REQ_SET_ANCHOR_OPCODE;
const SET_MARGIN: u16 = zwlr_layer_surface_v1::REQ_SET_MARGIN_OPCODE;
const ACK_CONFIGURE: u16 = zwlr_layer_surface_v1::REQ_ACK_CONFIGURE_OPCODE;
const COMMIT: u16 = wl_surface::REQ_COMMIT_OPCODE;
const SYNC: u16 = wl_display::REQ_SYNC_OPCODE;

fn pill() -> Size {
    Size::new(174.dp(), 48.dp())
}

fn layout(horizontal: AxisPlacement) -> LayerLayout {
    LayerLayout {
        margins: LayerMargins::default(),
        horizontal,
        vertical: AxisPlacement::Start(Extent::Content),
        exclusive_zone: ExclusiveZone::IgnoreOthers,
    }
}

fn pill_geometry() -> Result<PanelGeometry, TestError> {
    let content = ContentSize::try_from(pill())?;
    Ok(PanelGeometry::of(
        layout(AxisPlacement::End(Extent::Content)),
        content,
    ))
}

fn bar_geometry() -> Result<PanelGeometry, TestError> {
    let content = ContentSize::try_from(Size::new(300.dp(), 36.dp()))?;
    Ok(PanelGeometry::of(layout(AxisPlacement::Fill), content))
}

fn state(geometry: PanelGeometry, configure: Option<ConfigureToken>) -> SurfaceState {
    let mut state = role_state(geometry);
    if let Some(token) = configure {
        state.apply(SurfaceChange::Configure(token));
    }
    state
}

fn frame_at(size: Size, density: Density, state: &SurfaceState) -> PresentFrame<'_> {
    PresentFrame {
        time: FrameTime::default(),
        scaled_viewport: ScaledViewport {
            viewport: Viewport::new(size, density),
            scale: PixelScale::SQUARE,
        },
        present_at: None,
        state,
    }
}

fn frame(size: Size, state: &SurfaceState) -> PresentFrame<'_> {
    frame_at(size, Density::ONE, state)
}

struct ResizedLayer {
    client: LayerClient,
    surface: u32,
    viewport: Option<u32>,
    role: u32,
    display: u32,
}

impl ResizedLayer {
    fn open(geometry: PanelGeometry) -> Result<Self, TestError> {
        Self::open_with(geometry, true)
    }

    fn open_with(geometry: PanelGeometry, viewport: bool) -> Result<Self, TestError> {
        let mut client = LayerClient::new(4)?;
        let viewport = if viewport {
            Some(client.add_viewport()?.id().protocol_id())
        } else {
            None
        };
        let role = client
            .layer(geometry, KeyboardMode::Off)?
            .id()
            .protocol_id();
        assert_ne!(client.flush()?, []);
        Ok(Self {
            surface: client.surface.id().protocol_id(),
            display: client.compositor.connection.display().id().protocol_id(),
            client,
            viewport,
            role,
        })
    }

    fn control(&mut self) -> Result<&mut Control, LayerTestError> {
        self.client.control.as_mut().ok_or(LayerTestError::NoLayer)
    }

    fn viewport(&self) -> Result<u32, WireTestError> {
        self.viewport.ok_or(WireTestError::Missing("the viewport"))
    }

    fn configure(&mut self, serial: u32) -> Result<ConfigureToken, TestError> {
        let token = ConfigureToken::default();
        self.control()?.receive(LayerConfigure {
            token: token.clone(),
            serial: ProtocolSerial::new(serial),
        });
        Ok(token)
    }

    fn present(&mut self, frame: &PresentFrame) -> Result<Vec<WireMessage>, TestError> {
        let control = self.control()?;
        control.prepare(frame)?;
        control.before_present(frame);
        control.after_present(FrameOutcome::Shown);
        self.client.flush()
    }

    fn commit(&mut self, state: &SurfaceState) -> Result<CommitOutcome, TestError> {
        Ok(self.control()?.commit_state(state)?)
    }

    fn handshake(&self, sent: &[WireMessage]) -> Vec<(u32, u16, Vec<u32>)> {
        let destination = self.viewport.map(|viewport| (viewport, SET_DESTINATION));
        let handshake: Vec<_> = destination
            .into_iter()
            .chain([
                (self.surface, SET_BUFFER_SCALE),
                (self.role, SET_SIZE),
                (self.role, SET_ANCHOR),
                (self.role, SET_MARGIN),
                (self.role, ACK_CONFIGURE),
                (self.surface, COMMIT),
            ])
            .collect();
        (sent.iter())
            .filter(|message| handshake.contains(&(message.object, message.opcode)))
            .map(|message| (message.object, message.opcode, message.arguments.clone()))
            .collect()
    }

    fn syncs(&self, sent: &[WireMessage]) -> usize {
        (sent.iter())
            .filter(|message| (message.object, message.opcode) == (self.display, SYNC))
            .count()
    }
}

#[test]
fn a_frame_whose_present_is_skipped_leaves_its_viewport_destination_out_of_a_later_state_commit()
-> Result<(), TestError> {
    for outcome in [None, Some(FrameOutcome::Pending)] {
        let mut layer = ResizedLayer::open(bar_geometry()?)?;
        let bar = state(bar_geometry()?, None);
        let _first_frame = layer.present(&frame(Size::new(2036.dp(), 36.dp()), &bar))?;
        layer.control()?.prepare(&frame(pill(), &bar))?;
        if let Some(outcome) = outcome {
            layer.control()?.after_present(outcome);
        }
        assert_eq!(layer.commit(&bar)?, CommitOutcome::Committed);
        assert_eq!(
            layer.client.flush()?,
            vec![WireMessage::new(layer.surface, COMMIT, &[])]
        );
    }
    Ok(())
}

#[test]
fn a_frame_that_fails_after_queuing_its_surface_state_keeps_a_later_state_commit_off_the_wire()
-> Result<(), TestError> {
    for outcome in [None, Some(FrameOutcome::Stale)] {
        let mut layer = ResizedLayer::open(bar_geometry()?)?;
        let viewport = layer.viewport()?;
        let bar = state(bar_geometry()?, None);
        let _first_frame = layer.present(&frame(Size::new(2036.dp(), 36.dp()), &bar))?;
        let configured = layer.configure(1)?;
        let pill_state = state(pill_geometry()?, Some(configured));
        let failed = frame(pill(), &pill_state);
        layer.control()?.prepare(&failed)?;
        layer.control()?.before_present(&failed);
        if let Some(outcome) = outcome {
            layer.control()?.after_present(outcome);
        }
        let queued = layer.client.flush()?;
        assert_eq!(layer.syncs(&queued), 0);
        assert_eq!(layer.commit(&pill_state)?, CommitOutcome::AwaitsFrame);
        assert_eq!(layer.commit(&bar)?, CommitOutcome::AwaitsFrame);
        assert_eq!(layer.client.flush()?, []);
        let sent = layer.present(&frame(pill(), &pill_state))?;
        let anchor = (Anchor::Right | Anchor::Top).bits();
        assert_eq!(
            layer.handshake(&sent),
            vec![
                (viewport, SET_DESTINATION, vec![174, 48]),
                (layer.role, SET_SIZE, vec![174, 48]),
                (layer.role, SET_ANCHOR, vec![anchor]),
                (layer.surface, COMMIT, vec![]),
            ]
        );
        assert_eq!(layer.syncs(&sent), 1);
        assert_eq!(layer.commit(&pill_state)?, CommitOutcome::Committed);
        assert_eq!(
            layer.client.flush()?,
            vec![WireMessage::new(layer.surface, COMMIT, &[])]
        );
    }
    Ok(())
}

#[test]
fn a_state_commit_sends_a_new_layer_size_at_once_and_keeps_the_shown_buffer()
-> Result<(), TestError> {
    let mut layer = ResizedLayer::open(bar_geometry()?)?;
    let bar = state(bar_geometry()?, None);
    let _first_frame = layer.present(&frame(Size::new(2036.dp(), 36.dp()), &bar))?;
    let pill_state = state(pill_geometry()?, None);
    assert_eq!(layer.commit(&pill_state)?, CommitOutcome::Committed);
    let sent = layer.client.flush()?;
    let anchor = (Anchor::Right | Anchor::Top).bits();
    assert_eq!(
        layer.handshake(&sent),
        vec![
            (layer.role, SET_SIZE, vec![174, 48]),
            (layer.role, SET_ANCHOR, vec![anchor]),
            (layer.surface, COMMIT, vec![]),
        ]
    );
    assert_eq!(layer.syncs(&sent), 1);
    Ok(())
}

#[test]
fn a_frame_that_carries_a_new_layer_layout_attaches_its_buffer_before_a_commit_of_that_layout()
-> Result<(), TestError> {
    let mut layer = ResizedLayer::open(bar_geometry()?)?;
    let viewport = layer.viewport()?;
    let bar = state(bar_geometry()?, None);
    let _first_frame = layer.present(&frame(Size::new(2036.dp(), 36.dp()), &bar))?;
    let pill_state = state(pill_geometry()?, None);
    let carrying = frame(Size::new(2036.dp(), 36.dp()), &pill_state);
    layer.control()?.prepare(&carrying)?;
    layer.control()?.before_present(&carrying);
    let attached = layer.client.flush()?;
    assert_eq!(
        layer.handshake(&attached),
        vec![(viewport, SET_DESTINATION, vec![2036, 36])]
    );
    assert_eq!(layer.syncs(&attached), 0);
    layer.control()?.after_present(FrameOutcome::Shown);
    let laid_out = layer.client.flush()?;
    let anchor = (Anchor::Right | Anchor::Top).bits();
    assert_eq!(
        layer.handshake(&laid_out),
        vec![
            (layer.role, SET_SIZE, vec![174, 48]),
            (layer.role, SET_ANCHOR, vec![anchor]),
            (layer.surface, COMMIT, vec![]),
        ]
    );
    assert_eq!(layer.syncs(&laid_out), 1);
    Ok(())
}

#[test]
fn a_state_commit_sends_a_layer_layout_that_keeps_the_size_of_the_shown_buffer()
-> Result<(), TestError> {
    let mut layer = ResizedLayer::open(pill_geometry()?)?;
    let pill_state = state(pill_geometry()?, None);
    let _first_frame = layer.present(&frame(pill(), &pill_state))?;
    let start = PanelGeometry::of(
        layout(AxisPlacement::Start(Extent::Content)),
        ContentSize::try_from(pill())?,
    );
    assert_eq!(layer.commit(&state(start, None))?, CommitOutcome::Committed);
    let anchor = (Anchor::Left | Anchor::Top).bits();
    let sent = layer.client.flush()?;
    assert_eq!(
        layer.handshake(&sent),
        vec![
            (layer.role, SET_ANCHOR, vec![anchor]),
            (layer.surface, COMMIT, vec![]),
        ]
    );
    assert_eq!(layer.syncs(&sent), 1);
    Ok(())
}

#[test]
fn a_margin_change_reaches_the_compositor_at_once_while_the_shown_buffer_is_below_the_layer_size()
-> Result<(), TestError> {
    let mut layer = ResizedLayer::open(pill_geometry()?)?;
    let pill_state = state(pill_geometry()?, None);
    let clamped = Size::new(160.dp(), 48.dp());
    let _first_frame = layer.present(&frame(clamped, &pill_state))?;
    let mut moved = layout(AxisPlacement::End(Extent::Content));
    moved.margins.right = FiniteDp::try_new(8.dp())?;
    let moved = PanelGeometry::of(moved, ContentSize::try_from(pill())?);
    assert_eq!(layer.commit(&state(moved, None))?, CommitOutcome::Committed);
    let sent = layer.client.flush()?;
    assert_eq!(
        layer.handshake(&sent),
        vec![
            (layer.role, SET_MARGIN, vec![0, 8, 0, 0]),
            (layer.surface, COMMIT, vec![]),
        ]
    );
    assert_eq!(layer.syncs(&sent), 1);
    Ok(())
}

#[test]
fn a_frame_that_keeps_its_layer_layout_asks_for_no_roundtrip() -> Result<(), TestError> {
    let mut layer = ResizedLayer::open(pill_geometry()?)?;
    let pill_state = state(pill_geometry()?, None);
    let sent = layer.present(&frame(pill(), &pill_state))?;
    assert_eq!(layer.syncs(&sent), 0);
    Ok(())
}

#[test]
fn a_dense_surface_places_its_buffer_at_its_logical_size_through_the_viewport()
-> Result<(), TestError> {
    let densities = [
        Density::from_ratio(2.0, 1.0)?,
        Density::from_ratio(3.0, 2.0)?,
    ];
    for density in densities {
        let mut layer = ResizedLayer::open(pill_geometry()?)?;
        let viewport = layer.viewport()?;
        let pill_state = state(pill_geometry()?, None);
        let sent = layer.present(&frame_at(pill(), density, &pill_state))?;
        assert_eq!(
            layer.handshake(&sent),
            vec![(viewport, SET_DESTINATION, vec![174, 48])]
        );
    }
    Ok(())
}

#[test]
fn a_dense_surface_without_a_viewport_scales_its_buffer_by_the_density_rounded_up()
-> Result<(), TestError> {
    for (pixels, dp) in [(2.0, 1.0), (3.0, 2.0)] {
        let mut layer = ResizedLayer::open_with(pill_geometry()?, false)?;
        let pill_state = state(pill_geometry()?, None);
        let density = Density::from_ratio(pixels, dp)?;
        let sent = layer.present(&frame_at(pill(), density, &pill_state))?;
        assert_eq!(
            layer.handshake(&sent),
            vec![(layer.surface, SET_BUFFER_SCALE, vec![2])]
        );
    }
    Ok(())
}

#[test]
fn a_pill_that_fills_a_bar_and_returns_attaches_each_new_size_only_with_the_acknowledgement_of_its_configure()
-> Result<(), TestError> {
    let mut layer = ResizedLayer::open(pill_geometry()?)?;
    let (role, surface, viewport) = (layer.role, layer.surface, layer.viewport()?);
    let configured = layer.configure(1)?;
    let opened = state(pill_geometry()?, Some(configured));
    let sent = layer.present(&frame(pill(), &opened))?;
    assert_eq!(
        layer.handshake(&sent),
        vec![
            (viewport, SET_DESTINATION, vec![174, 48]),
            (role, ACK_CONFIGURE, vec![1]),
        ]
    );
    assert_eq!(
        layer.commit(&state(bar_geometry()?, None))?,
        CommitOutcome::Committed
    );
    let sent = layer.client.flush()?;
    let filled = (Anchor::Left | Anchor::Right | Anchor::Top).bits();
    assert_eq!(
        layer.handshake(&sent),
        vec![
            (role, SET_SIZE, vec![0, 36]),
            (role, SET_ANCHOR, vec![filled]),
            (surface, COMMIT, vec![]),
        ]
    );
    assert_eq!(layer.syncs(&sent), 1);
    let configured = layer.configure(2)?;
    let bar = state(bar_geometry()?, Some(configured));
    let sent = layer.present(&frame(Size::new(2036.dp(), 36.dp()), &bar))?;
    assert_eq!(
        layer.handshake(&sent),
        vec![
            (viewport, SET_DESTINATION, vec![2036, 36]),
            (role, ACK_CONFIGURE, vec![2]),
        ]
    );
    assert_eq!(layer.syncs(&sent), 0);
    assert_eq!(
        layer.commit(&state(pill_geometry()?, None))?,
        CommitOutcome::Committed
    );
    let sent = layer.client.flush()?;
    let anchor = (Anchor::Right | Anchor::Top).bits();
    assert_eq!(
        layer.handshake(&sent),
        vec![
            (role, SET_SIZE, vec![174, 48]),
            (role, SET_ANCHOR, vec![anchor]),
            (surface, COMMIT, vec![]),
        ]
    );
    assert_eq!(layer.syncs(&sent), 1);
    let configured = layer.configure(3)?;
    let settled = state(pill_geometry()?, Some(configured));
    let sent = layer.present(&frame(pill(), &settled))?;
    assert_eq!(
        layer.handshake(&sent),
        vec![
            (viewport, SET_DESTINATION, vec![174, 48]),
            (role, ACK_CONFIGURE, vec![3]),
        ]
    );
    Ok(())
}

#[test]
fn a_state_commit_leaves_the_acknowledgement_of_a_configure_to_the_next_buffer()
-> Result<(), TestError> {
    for outcome in [None, Some(FrameOutcome::Pending)] {
        let mut layer = ResizedLayer::open(pill_geometry()?)?;
        let (role, viewport) = (layer.role, layer.viewport()?);
        let opened = state(pill_geometry()?, None);
        let sent = layer.present(&frame(pill(), &opened))?;
        assert_eq!(
            layer.handshake(&sent),
            vec![(viewport, SET_DESTINATION, vec![174, 48])]
        );
        let configured = layer.configure(1)?;
        let answered = state(pill_geometry()?, Some(configured));
        layer.control()?.prepare(&frame(pill(), &answered))?;
        if let Some(outcome) = outcome {
            layer.control()?.after_present(outcome);
        }
        assert_eq!(layer.commit(&answered)?, CommitOutcome::Committed);
        assert_eq!(
            layer.client.flush()?,
            vec![WireMessage::new(layer.surface, COMMIT, &[])]
        );
        let sent = layer.present(&frame(pill(), &answered))?;
        assert_eq!(
            layer.handshake(&sent),
            vec![
                (viewport, SET_DESTINATION, vec![174, 48]),
                (role, ACK_CONFIGURE, vec![1]),
            ]
        );
    }
    Ok(())
}
