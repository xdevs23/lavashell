// SPDX-License-Identifier: GPL-3.0-only
use super::*;
use crate::geometry::{Axis, Insets};
use crate::window::{WINDOW, WindowCapabilities, WindowRegion, WindowRequestQueue, WindowState};
use lavashell_enum_values::FlagSet;

const MARGIN: Dp = Dp::new(8.0);

fn floating() -> WindowState {
    WindowState {
        capabilities: WindowCapabilities::all(),
        ..WindowState::default()
    }
}

fn provide(view: &View, state: WindowState) {
    view.provide_window(WindowRequestQueue::default().handle(state, None));
}

fn framed_view(margin: Dp) -> View {
    View::new(crate::platform::fixture::facts(), move |ui| {
        let frame = Modifier::new()
            .fill_max_width()
            .fill_max_height()
            .padding(margin)
            .window_region(WindowRegion::Frame);
        ui.layout(Axis::Vertical, frame, |_| {});
    })
}

fn bounds_after_frame(view: &mut View) -> Result<Option<Rect>, TestError> {
    advance(&mut Scene::default(), view, WINDOW_SIZE, 0)?;
    Ok(view.window_bounds())
}

#[test]
fn a_view_that_shows_no_window_has_no_window_bounds() -> TestResult {
    let mut view = framed_view(MARGIN);
    assert_eq!(bounds_after_frame(&mut view)?, None);
    Ok(())
}

#[test]
fn the_window_bounds_are_the_content_of_the_frame_region() -> TestResult {
    let mut view = View::new(crate::platform::fixture::facts(), |ui| {
        let around = Modifier::new().padding_xy(20.dp(), 10.dp());
        let frame = Modifier::new()
            .padding(MARGIN)
            .window_region(WindowRegion::Frame);
        ui.layout(Axis::Vertical, around, |ui| {
            ui.layout(Axis::Vertical, frame, |ui| {
                ui.spacer(40.dp(), 30.dp(), Modifier::new());
            });
        });
    });
    provide(&view, floating());
    let content = Rect::new(28.dp(), 18.dp(), 40.dp(), 30.dp());
    assert_eq!(bounds_after_frame(&mut view)?, Some(content));
    Ok(())
}

#[test]
fn the_window_bounds_leave_out_the_margin_around_a_frame_that_fills_the_view() -> TestResult {
    let mut view = framed_view(MARGIN);
    provide(&view, floating());
    let inside_margin = Rect::new(
        MARGIN,
        MARGIN,
        WINDOW_SIZE.width - MARGIN * 2.0,
        WINDOW_SIZE.height - MARGIN * 2.0,
    );
    assert_eq!(bounds_after_frame(&mut view)?, Some(inside_margin));
    Ok(())
}

#[test]
fn a_window_without_a_frame_region_is_bounded_by_the_whole_view() -> TestResult {
    let mut view = View::new(crate::platform::fixture::facts(), |ui| {
        ui.spacer(40.dp(), 30.dp(), Modifier::new());
    });
    provide(&view, floating());
    assert_eq!(
        bounds_after_frame(&mut view)?,
        Some(Rect::from_size(WINDOW_SIZE))
    );
    Ok(())
}

#[test]
fn the_window_bounds_return_to_the_whole_view_once_the_frame_drops_its_margin() -> TestResult {
    let mut view = View::new(crate::platform::fixture::facts(), |ui| {
        let floats = (ui.local(&WINDOW)).is_some_and(|window| window.state().floating());
        let margin = if floats { MARGIN } else { Dp::ZERO };
        let frame = Modifier::new()
            .fill_max_width()
            .fill_max_height()
            .padding(margin)
            .window_region(WindowRegion::Frame);
        ui.layout(Axis::Vertical, frame, |_| {});
    });
    let mut scene = Scene::default();
    provide(&view, floating());
    advance(&mut scene, &mut view, WINDOW_SIZE, 0)?;
    let inset = Rect::from_size(WINDOW_SIZE).inset(Insets::all(MARGIN));
    assert_eq!(view.window_bounds(), Some(inset));
    let maximized = WindowState {
        maximized: true,
        ..floating()
    };
    provide(&view, maximized);
    advance(&mut scene, &mut view, WINDOW_SIZE, 16)?;
    assert_eq!(view.window_bounds(), Some(Rect::from_size(WINDOW_SIZE)));
    provide(&view, floating());
    advance(&mut scene, &mut view, WINDOW_SIZE, 32)?;
    assert_eq!(view.window_bounds(), Some(inset));
    Ok(())
}

#[test]
fn a_frame_whose_margin_leaves_no_content_bounds_the_window_by_the_whole_view() -> TestResult {
    let mut view = framed_view(WINDOW_SIZE.height);
    provide(&view, floating());
    assert_eq!(
        bounds_after_frame(&mut view)?,
        Some(Rect::from_size(WINDOW_SIZE))
    );
    Ok(())
}

#[test]
fn a_frame_reaching_past_the_view_bounds_the_window_by_its_part_inside_the_view() -> TestResult {
    let mut view = View::new(crate::platform::fixture::facts(), |ui| {
        let frame = Modifier::new()
            .padding(MARGIN)
            .window_region(WindowRegion::Frame);
        ui.layout(Axis::Horizontal, Modifier::new(), |ui| {
            ui.spacer(480.dp(), 30.dp(), Modifier::new());
            ui.layout(Axis::Vertical, frame, |ui| {
                ui.spacer(40.dp(), 30.dp(), Modifier::new());
            });
        });
    });
    provide(&view, floating());
    let inside = Rect::new(488.dp(), MARGIN, 12.dp(), 30.dp());
    assert_eq!(bounds_after_frame(&mut view)?, Some(inside));
    Ok(())
}

#[test]
fn a_window_in_an_empty_view_has_no_window_bounds() -> TestResult {
    let mut view = framed_view(MARGIN);
    provide(&view, floating());
    advance(&mut Scene::default(), &mut view, Size::ZERO, 0)?;
    assert_eq!(view.window_bounds(), None);
    Ok(())
}

#[test]
fn a_hidden_frame_region_leaves_the_window_bounded_by_the_whole_view() -> TestResult {
    let mut view = View::new(crate::platform::fixture::facts(), |ui| {
        let frame = Modifier::new()
            .fill_max_width()
            .fill_max_height()
            .padding(MARGIN)
            .shown_when(false)
            .window_region(WindowRegion::Frame);
        ui.layout(Axis::Vertical, frame, |_| {});
    });
    provide(&view, floating());
    assert_eq!(
        bounds_after_frame(&mut view)?,
        Some(Rect::from_size(WINDOW_SIZE))
    );
    Ok(())
}
