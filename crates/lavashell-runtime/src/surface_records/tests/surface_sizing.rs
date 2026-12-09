// SPDX-License-Identifier: GPL-3.0-only
use super::surface_sizing::SurfaceSizing;
use super::*;
use crate::test_host::closed_hosted_views;
use lavashell_core::FlagSet;
use lavashell_core::geometry::{Axis, Rect};
use lavashell_core::units::Px;
use lavashell_core::window::{Edge, Edges, WindowRegion, WindowState};

const MARGIN: Dp = Dp::new(8.0);

fn framed_view() -> View {
    View::new(lavashell_test_fixtures::facts(), |ui| {
        let frame = Modifier::new()
            .fill_max_width()
            .fill_max_height()
            .padding(MARGIN)
            .window_region(WindowRegion::Frame);
        ui.layout(Axis::Vertical, frame, |_| {});
    })
}

fn fixed_frame_view() -> View {
    View::new(lavashell_test_fixtures::facts(), |ui| {
        let frame = Modifier::new()
            .size(40.dp(), 30.dp())
            .window_region(WindowRegion::Frame);
        ui.layout(Axis::Vertical, frame, |_| {});
    })
}

fn view_framed_by(margin: impl Fn(Dp) -> Dp + 'static) -> View {
    View::new(lavashell_test_fixtures::facts(), move |ui| {
        let frame = Modifier::new()
            .fill_max_width()
            .fill_max_height()
            .padding(margin(ui.viewport().size.width))
            .window_region(WindowRegion::Frame);
        ui.layout(Axis::Vertical, frame, |_| {});
    })
}

fn floating() -> WindowState {
    WindowState {
        capabilities: WindowCapabilities::all(),
        ..WindowState::default()
    }
}

fn configure_window(width: Option<Dp>, height: Option<Dp>) -> SurfaceEvent {
    configure_state(width, height, floating())
}

fn configure_state(width: Option<Dp>, height: Option<Dp>, state: WindowState) -> SurfaceEvent {
    SurfaceEvent::Configured {
        width,
        height,
        token: None,
        window: Some(state),
    }
}

fn surface_size(records: &SurfaceRecords, surface: SurfaceId) -> Option<Size> {
    (records.open_viewport(surface)).map(|viewport| viewport.size)
}

fn open_window(records: &mut SurfaceRecords, view: View, window: Size) -> TestResult<SurfaceId> {
    let surface = records.open(view, window, Density::ONE, None)?;
    assert_eq!(records.handle(surface, &configure_window(None, None)), None);
    Ok(surface)
}

fn frame_and_fit(records: &mut SurfaceRecords, surface: SurfaceId) -> TestResult<WindowFit> {
    frame(records, surface)?;
    let fit = (records.fit_window(surface)).ok_or(SurfaceRecordsTestError::NotOpen)?;
    assert_eq!(fit == WindowFit::Resized, needs_frame(records, surface));
    Ok(fit)
}

#[test]
fn a_window_keeps_its_size_and_its_surface_grows_by_the_margin_around_its_frame() -> TestResult {
    let mut records = SurfaceRecords::new(&PreferenceOverrides::default(), closed_hosted_views());
    let window = Size::new(100.dp(), 50.dp());
    let surface = open_window(&mut records, framed_view(), window)?;
    assert_eq!(frame_and_fit(&mut records, surface)?, WindowFit::Resized);
    assert_eq!(
        surface_size(&records, surface),
        Some(Size::new(116.dp(), 66.dp()))
    );
    let inside_margin = Rect::new(MARGIN, MARGIN, window.width, window.height);
    assert_eq!(
        frame_and_fit(&mut records, surface)?,
        WindowFit::Fits(inside_margin)
    );
    assert_eq!(
        frame_and_fit(&mut records, surface)?,
        WindowFit::Fits(inside_margin)
    );
    Ok(())
}

#[test]
fn a_configured_length_is_the_window_length_and_the_surface_keeps_the_margin_around_it()
-> TestResult {
    let mut records = SurfaceRecords::new(&PreferenceOverrides::default(), closed_hosted_views());
    let surface = open_window(&mut records, framed_view(), Size::new(100.dp(), 50.dp()))?;
    assert_eq!(frame_and_fit(&mut records, surface)?, WindowFit::Resized);
    let configured = configure_window(Some(300.dp()), None);
    assert_eq!(records.handle(surface, &configured), None);
    assert_eq!(
        surface_size(&records, surface),
        Some(Size::new(316.dp(), 66.dp()))
    );
    let inside_margin = Rect::new(MARGIN, MARGIN, 300.dp(), 50.dp());
    assert_eq!(
        frame_and_fit(&mut records, surface)?,
        WindowFit::Fits(inside_margin)
    );
    Ok(())
}

#[test]
fn a_view_that_shows_no_window_has_no_window_fit_and_keeps_its_configured_size() -> TestResult {
    let mut records = SurfaceRecords::new(&PreferenceOverrides::default(), closed_hosted_views());
    let surface = records.open(
        framed_view(),
        Size::new(100.dp(), 50.dp()),
        Density::ONE,
        None,
    )?;
    assert_eq!(records.handle(surface, &configure(Some(200.dp()))), None);
    frame(&mut records, surface)?;
    assert_eq!(records.fit_window(surface), None);
    assert_eq!(
        surface_size(&records, surface),
        Some(Size::new(200.dp(), 50.dp()))
    );
    Ok(())
}

#[test]
fn a_frame_that_keeps_its_size_on_a_grown_surface_leaves_the_surface_at_the_configured_size()
-> TestResult {
    let mut records = SurfaceRecords::new(&PreferenceOverrides::default(), closed_hosted_views());
    let window = Size::new(100.dp(), 50.dp());
    let surface = open_window(&mut records, fixed_frame_view(), window)?;
    assert_eq!(frame_and_fit(&mut records, surface)?, WindowFit::Resized);
    assert_eq!(
        surface_size(&records, surface),
        Some(Size::new(160.dp(), 70.dp()))
    );
    assert_eq!(frame_and_fit(&mut records, surface)?, WindowFit::Resized);
    assert_eq!(surface_size(&records, surface), Some(window));
    let frame = Rect::new(Dp::ZERO, Dp::ZERO, 40.dp(), 30.dp());
    for _ in 0..3 {
        assert_eq!(
            frame_and_fit(&mut records, surface)?,
            WindowFit::Fits(frame)
        );
        assert_eq!(surface_size(&records, surface), Some(window));
    }
    Ok(())
}

#[test]
fn a_margin_that_vanishes_on_the_grown_surface_leaves_the_surface_at_the_configured_size()
-> TestResult {
    let mut records = SurfaceRecords::new(&PreferenceOverrides::default(), closed_hosted_views());
    let narrow_only = |width: Dp| if width < 110.dp() { MARGIN } else { Dp::ZERO };
    let window = Size::new(100.dp(), 50.dp());
    let surface = open_window(&mut records, view_framed_by(narrow_only), window)?;
    assert_eq!(frame_and_fit(&mut records, surface)?, WindowFit::Resized);
    assert_eq!(
        surface_size(&records, surface),
        Some(Size::new(116.dp(), 66.dp()))
    );
    assert_eq!(frame_and_fit(&mut records, surface)?, WindowFit::Resized);
    assert_eq!(surface_size(&records, surface), Some(window));
    let inside_margin = Rect::new(MARGIN, MARGIN, 84.dp(), 34.dp());
    for _ in 0..3 {
        assert_eq!(
            frame_and_fit(&mut records, surface)?,
            WindowFit::Fits(inside_margin)
        );
        assert_eq!(surface_size(&records, surface), Some(window));
    }
    Ok(())
}

#[test]
fn a_margin_dropped_below_a_width_settles_at_each_configured_window_length() -> TestResult {
    let mut records = SurfaceRecords::new(&PreferenceOverrides::default(), closed_hosted_views());
    let wide_only = |width: Dp| if width < 110.dp() { Dp::ZERO } else { MARGIN };
    let surface = open_window(
        &mut records,
        view_framed_by(wide_only),
        Size::new(100.dp(), 50.dp()),
    )?;
    let whole = Rect::new(Dp::ZERO, Dp::ZERO, 100.dp(), 50.dp());
    assert_eq!(
        frame_and_fit(&mut records, surface)?,
        WindowFit::Fits(whole)
    );
    let configure_width = |records: &mut SurfaceRecords, width| {
        assert_eq!(
            records.handle(surface, &configure_window(Some(width), None)),
            None
        );
    };
    configure_width(&mut records, 120.dp());
    assert_eq!(frame_and_fit(&mut records, surface)?, WindowFit::Resized);
    let wide = Rect::new(MARGIN, MARGIN, 120.dp(), 50.dp());
    assert_eq!(frame_and_fit(&mut records, surface)?, WindowFit::Fits(wide));
    assert_eq!(
        surface_size(&records, surface),
        Some(Size::new(136.dp(), 66.dp()))
    );
    configure_width(&mut records, 100.dp());
    let narrow = Rect::new(MARGIN, MARGIN, 100.dp(), 50.dp());
    assert_eq!(
        frame_and_fit(&mut records, surface)?,
        WindowFit::Fits(narrow)
    );
    assert_eq!(
        frame_and_fit(&mut records, surface)?,
        WindowFit::Fits(narrow)
    );
    assert_eq!(
        surface_size(&records, surface),
        Some(Size::new(116.dp(), 66.dp()))
    );
    Ok(())
}

#[test]
fn a_margin_refused_for_one_configure_is_tried_again_after_the_next() -> TestResult {
    let mut records = SurfaceRecords::new(&PreferenceOverrides::default(), closed_hosted_views());
    let window = Size::new(100.dp(), 50.dp());
    let surface = open_window(&mut records, fixed_frame_view(), window)?;
    assert_eq!(frame_and_fit(&mut records, surface)?, WindowFit::Resized);
    assert_eq!(frame_and_fit(&mut records, surface)?, WindowFit::Resized);
    let frame = Rect::new(Dp::ZERO, Dp::ZERO, 40.dp(), 30.dp());
    assert_eq!(
        frame_and_fit(&mut records, surface)?,
        WindowFit::Fits(frame)
    );
    assert_eq!(records.handle(surface, &configure_window(None, None)), None);
    assert_eq!(frame_and_fit(&mut records, surface)?, WindowFit::Resized);
    Ok(())
}

#[test]
fn a_window_without_a_free_edge_keeps_its_surface_at_the_configured_size() -> TestResult {
    let held = [
        WindowState {
            maximized: true,
            ..floating()
        },
        WindowState {
            fullscreen: true,
            ..floating()
        },
        WindowState {
            tiled: Edges::all(),
            ..floating()
        },
    ];
    for state in held {
        let mut records =
            SurfaceRecords::new(&PreferenceOverrides::default(), closed_hosted_views());
        let surface = open_window(&mut records, framed_view(), Size::new(100.dp(), 50.dp()))?;
        assert_eq!(frame_and_fit(&mut records, surface)?, WindowFit::Resized);
        let output = Size::new(300.dp(), 200.dp());
        let configured = configure_state(Some(output.width), Some(output.height), state);
        assert_eq!(records.handle(surface, &configured), None);
        assert_eq!(surface_size(&records, surface), Some(output));
        let inside_margin = Rect::new(MARGIN, MARGIN, 284.dp(), 184.dp());
        assert_eq!(
            frame_and_fit(&mut records, surface)?,
            WindowFit::Fits(inside_margin)
        );
        assert_eq!(surface_size(&records, surface), Some(output));
    }
    Ok(())
}

#[test]
fn a_window_tiled_on_some_edges_still_grows_by_its_margin() -> TestResult {
    let mut records = SurfaceRecords::new(&PreferenceOverrides::default(), closed_hosted_views());
    let surface = records.open(
        framed_view(),
        Size::new(100.dp(), 50.dp()),
        Density::ONE,
        None,
    )?;
    let tiled = WindowState {
        tiled: Edges::new([Edge::Left, Edge::Top]),
        ..floating()
    };
    assert_eq!(
        records.handle(surface, &configure_state(None, None, tiled)),
        None
    );
    assert_eq!(frame_and_fit(&mut records, surface)?, WindowFit::Resized);
    let inside_margin = Rect::new(MARGIN, MARGIN, 100.dp(), 50.dp());
    assert_eq!(
        frame_and_fit(&mut records, surface)?,
        WindowFit::Fits(inside_margin)
    );
    Ok(())
}

#[test]
fn a_margin_within_half_a_pixel_of_the_kept_one_keeps_the_surface() {
    let window = Size::new(100.dp(), 50.dp());
    let mut sizing = SurfaceSizing::new(window);
    sizing.configure(None, None, Some(floating()));
    let pixel = Density::ONE.to_dp(Px::new(1.0));
    let shrunk = Rect::new(MARGIN, MARGIN, 84.dp(), 34.dp());
    assert_eq!(sizing.fit(shrunk, pixel), WindowFit::Resized);
    let grown = sizing.surface();
    let drifted = Rect::new(MARGIN, MARGIN, Dp::new(100.0 + 1e-9), Dp::new(50.0 - 1e-9));
    assert_eq!(sizing.fit(drifted, pixel), WindowFit::Fits(drifted));
    assert_eq!(sizing.fit(drifted, pixel), WindowFit::Fits(drifted));
    assert_eq!(sizing.surface(), grown);
    let pixel_off = Rect::new(MARGIN, MARGIN, Dp::new(100.6), 50.dp());
    assert_eq!(sizing.fit(pixel_off, pixel), WindowFit::Resized);
}
