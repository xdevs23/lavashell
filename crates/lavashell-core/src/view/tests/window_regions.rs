// SPDX-License-Identifier: GPL-3.0-only
use super::*;
use crate::geometry::Axis;
use crate::window::{
    ResizeEdge, WindowCapabilities, WindowControl, WindowGrab, WindowRegion, WindowRequestQueue,
    WindowState,
};
use lavashell_enum_values::FlagSet;
use std::cell::Cell;
use std::rc::Rc;

fn at(x: i32, y: i32) -> Point {
    Point::new(x.dp(), y.dp())
}

fn provide_window_offering(view: &View, capabilities: WindowCapabilities) {
    let state = WindowState {
        capabilities,
        ..WindowState::default()
    };
    view.provide_window(WindowRequestQueue::default().handle(state, None));
}

fn movable_view(compose: impl FnMut(&mut Ui) + 'static) -> View {
    let view = View::new(crate::platform::fixture::facts(), compose);
    provide_window_offering(&view, WindowCapabilities::new([WindowControl::Move]));
    view
}

#[test]
fn a_drag_region_is_reported_only_in_a_window_that_offers_moves() -> TestResult {
    let mut view = View::new(crate::platform::fixture::facts(), |ui| {
        let region = Modifier::new().window_region(WindowRegion::Drag);
        ui.spacer(40.dp(), 40.dp(), region);
    });
    advance(&mut Scene::default(), &mut view, WINDOW_SIZE, 0)?;
    let in_region = at(20, 20);
    assert_eq!(view.window_grab_at(in_region), None);
    provide_window_offering(&view, WindowCapabilities::new([WindowControl::Maximize]));
    assert_eq!(view.window_grab_at(in_region), None);
    provide_window_offering(&view, WindowCapabilities::new([WindowControl::Move]));
    assert_eq!(view.window_grab_at(in_region), Some(WindowGrab::Move));
    Ok(())
}

#[test]
fn a_point_in_two_stacked_regions_reports_the_topmost_region_that_the_window_offers() -> TestResult
{
    let mut view = View::new(crate::platform::fixture::facts(), |ui| {
        let frame = Modifier::new().padding(8.dp());
        let bar = Modifier::new().offset(-8.dp(), Dp::ZERO);
        ui.layout(
            Axis::Vertical,
            frame.window_region(WindowRegion::Frame),
            |ui| {
                ui.spacer(40.dp(), 40.dp(), bar.window_region(WindowRegion::Drag));
            },
        );
    });
    advance(&mut Scene::default(), &mut view, WINDOW_SIZE, 0)?;
    let in_bar_and_margin = at(4, 20);
    provide_window_offering(&view, WindowCapabilities::new([WindowControl::Move]));
    let moves = Some(WindowGrab::Move);
    assert_eq!(view.window_grab_at(in_bar_and_margin), moves);
    provide_window_offering(&view, WindowCapabilities::new([WindowControl::Resize]));
    let left = Some(WindowGrab::Resize(ResizeEdge::Left));
    assert_eq!(view.window_grab_at(in_bar_and_margin), left);
    provide_window_offering(&view, WindowCapabilities::all());
    assert_eq!(view.window_grab_at(in_bar_and_margin), moves);
    Ok(())
}

#[test]
fn a_drag_region_is_where_its_node_was_laid_out_except_under_nodes_painted_above_it() -> TestResult
{
    let mut view = movable_view(|ui| {
        let bar = Modifier::new()
            .fill_max_width()
            .window_region(WindowRegion::Drag);
        ui.layout(Axis::Horizontal, bar, |ui| {
            ui.spacer(40.dp(), 40.dp(), Modifier::new());
            let over_the_margin = Modifier::new().offset(-8.dp(), -8.dp());
            ui.spacer(40.dp(), 40.dp(), over_the_margin.on_activate(|_| {}));
        });
    });
    let mut scene = Scene::default();
    advance(&mut scene, &mut view, WINDOW_SIZE, 0)?;
    let (gap, button, right_end, below) = (at(20, 20), at(60, 20), at(450, 20), at(20, 60));
    assert_eq!(view.window_grab_at(gap), Some(WindowGrab::Move));
    assert_eq!(view.window_grab_at(button), None);
    assert_eq!(view.window_grab_at(right_end), Some(WindowGrab::Move));
    assert_eq!(view.window_grab_at(below), None);
    let narrower = Size::new(300.dp(), WINDOW_SIZE.height);
    advance(&mut scene, &mut view, narrower, 16)?;
    assert_eq!(view.window_grab_at(right_end), None);
    assert_eq!(view.window_grab_at(at(290, 20)), Some(WindowGrab::Move));
    Ok(())
}

#[test]
fn the_view_routes_pointer_input_past_a_window_region() -> TestResult {
    let activations = Rc::new(Cell::new(0));
    let activated = activations.clone();
    let mut view = movable_view(move |ui| {
        let activated = activated.clone();
        let button = Modifier::new().on_activate(move |_| activated.set(activated.get() + 1));
        ui.spacer(40.dp(), 40.dp(), button);
        let region = Modifier::new().window_region(WindowRegion::Drag);
        ui.spacer(80.dp(), 40.dp(), region);
    });
    let mut scene = Scene::default();
    advance(&mut scene, &mut view, WINDOW_SIZE, 0)?;
    let (over_button, beside_button) = (at(20, 20), at(60, 20));
    assert_eq!(view.window_grab_at(over_button), Some(WindowGrab::Move));
    view.input(InputEvent::Move(beside_button));
    assert_eq!(view.cursor(), ShownCursor::Own(Cursor::Default));
    press_and_release_at(&mut view, beside_button);
    assert_eq!(view.focus(), None);
    press_and_release_at(&mut view, over_button);
    assert_eq!(activations.get(), 1);
    Ok(())
}

#[test]
fn a_component_painted_from_its_earlier_frame_still_has_its_drag_region() -> TestResult {
    let mut view = movable_view(|ui| {
        ui.scoped("bar", Modifier::new(), |ui| {
            let region = Modifier::new().window_region(WindowRegion::Drag);
            ui.spacer(40.dp(), 40.dp(), region);
        });
    });
    let mut scene = Scene::default();
    advance(&mut scene, &mut view, WINDOW_SIZE, 0)?;
    view.invalidate();
    advance(&mut scene, &mut view, WINDOW_SIZE, 16)?;
    assert_eq!(view.stats().reused_components, 1);
    assert_eq!(view.window_grab_at(at(20, 20)), Some(WindowGrab::Move));
    Ok(())
}

#[test]
fn while_a_modal_is_open_only_the_drag_regions_inside_it_are_reported() -> TestResult {
    let open = State::new(false);
    let modal = open.clone();
    let mut view = movable_view(move |ui| {
        let region = || Modifier::new().window_region(WindowRegion::Drag);
        ui.layout(Axis::Vertical, Modifier::new(), |ui| {
            ui.spacer(40.dp(), 40.dp(), region());
            if modal.get() {
                ui.layout(Axis::Vertical, Modifier::new().modal(), |ui| {
                    ui.spacer(40.dp(), 40.dp(), region());
                });
            }
        });
    });
    let mut scene = Scene::default();
    advance(&mut scene, &mut view, WINDOW_SIZE, 0)?;
    let (in_bar, in_dialog) = (at(20, 20), at(20, 60));
    assert_eq!(view.window_grab_at(in_bar), Some(WindowGrab::Move));
    open.set(true);
    advance(&mut scene, &mut view, WINDOW_SIZE, 16)?;
    assert_eq!(view.window_grab_at(in_bar), None);
    assert_eq!(view.window_grab_at(in_dialog), Some(WindowGrab::Move));
    Ok(())
}

#[test]
fn a_node_stops_being_a_drag_region_while_it_is_disabled_or_hidden() -> TestResult {
    let hidden = State::new(false);
    let hide = hidden.clone();
    let mut view = movable_view(move |ui| {
        let region = || Modifier::new().window_region(WindowRegion::Drag);
        ui.layout(Axis::Vertical, Modifier::new(), |ui| {
            ui.spacer(40.dp(), 40.dp(), region().enabled(false));
            ui.layout(Axis::Vertical, Modifier::new().enabled(false), |ui| {
                ui.spacer(40.dp(), 40.dp(), region());
            });
            let shown = Modifier::new().shown_when(!hide.get());
            ui.layout(Axis::Vertical, shown, |ui| {
                ui.spacer(40.dp(), 40.dp(), region());
            });
        });
    });
    let mut scene = Scene::default();
    advance(&mut scene, &mut view, WINDOW_SIZE, 0)?;
    let (disabled, in_disabled, in_hideable) = (at(20, 20), at(20, 60), at(20, 100));
    assert_eq!(view.window_grab_at(disabled), None);
    assert_eq!(view.window_grab_at(in_disabled), None);
    assert_eq!(view.window_grab_at(in_hideable), Some(WindowGrab::Move));
    hidden.set(true);
    advance(&mut scene, &mut view, WINDOW_SIZE, 16)?;
    assert_eq!(view.window_grab_at(in_hideable), None);
    Ok(())
}

#[test]
fn a_drag_region_ends_at_the_edge_of_the_scroll_viewport_that_clips_it() -> TestResult {
    let scroll = crate::scroll::ScrollState::new(Axis::Vertical);
    let mut view = movable_view(move |ui| {
        ui.scroll(scroll.clone(), Modifier::new().height(60.dp()), |ui| {
            let taller_than_the_viewport = Modifier::new().window_region(WindowRegion::Drag);
            ui.spacer(80.dp(), 120.dp(), taller_than_the_viewport);
        });
    });
    advance(&mut Scene::default(), &mut view, WINDOW_SIZE, 0)?;
    let (in_viewport, below_viewport) = (at(20, 50), at(20, 70));
    assert_eq!(view.window_grab_at(in_viewport), Some(WindowGrab::Move));
    assert_eq!(view.window_grab_at(below_viewport), None);
    Ok(())
}

#[test]
fn an_activatable_node_tagged_as_a_drag_region_is_a_region_and_activates_on_a_press_sent_to_the_view()
-> TestResult {
    let activations = Rc::new(Cell::new(0));
    let activated = activations.clone();
    let mut view = movable_view(move |ui| {
        let activated = activated.clone();
        let button = Modifier::new().on_activate(move |_| activated.set(activated.get() + 1));
        ui.spacer(40.dp(), 40.dp(), button.window_region(WindowRegion::Drag));
    });
    advance(&mut Scene::default(), &mut view, WINDOW_SIZE, 0)?;
    let on_node = at(20, 20);
    assert_eq!(view.window_grab_at(on_node), Some(WindowGrab::Move));
    view.input(InputEvent::Move(on_node));
    assert_eq!(view.cursor(), ShownCursor::Own(Cursor::Pointer));
    press_and_release_at(&mut view, on_node);
    assert_eq!(activations.get(), 1);
    Ok(())
}

fn resizable_view(compose: impl FnMut(&mut Ui) + 'static) -> View {
    let view = View::new(crate::platform::fixture::facts(), compose);
    provide_window_offering(&view, WindowCapabilities::new([WindowControl::Resize]));
    view
}

fn window_frame() -> Modifier {
    let filling = Modifier::new().fill_max_width().fill_max_height();
    filling.padding(8.dp()).window_region(WindowRegion::Frame)
}

#[test]
fn a_press_in_the_margin_of_the_window_frame_resizes_along_the_edge_or_corner_under_it()
-> TestResult {
    let mut view = resizable_view(|ui| ui.spacer(Dp::ZERO, Dp::ZERO, window_frame()));
    let mut scene = Scene::default();
    advance(&mut scene, &mut view, WINDOW_SIZE, 0)?;
    let points = [
        (at(2, 2), ResizeEdge::TopLeft),
        (at(250, 2), ResizeEdge::Top),
        (at(498, 7), ResizeEdge::TopRight),
        (at(492, 150), ResizeEdge::Right),
        (at(498, 298), ResizeEdge::BottomRight),
        (at(250, 292), ResizeEdge::Bottom),
        (at(7, 298), ResizeEdge::BottomLeft),
        (at(2, 150), ResizeEdge::Left),
    ];
    for (point, edge) in points {
        assert_eq!(view.window_grab_at(point), Some(WindowGrab::Resize(edge)));
    }
    let (content, past_the_edge) = (at(8, 8), at(500, 150));
    assert_eq!(view.window_grab_at(content), None);
    assert_eq!(view.window_grab_at(past_the_edge), None);
    let narrower = Size::new(300.dp(), WINDOW_SIZE.height);
    advance(&mut scene, &mut view, narrower, 16)?;
    assert_eq!(view.window_grab_at(at(492, 150)), None);
    let right = Some(WindowGrab::Resize(ResizeEdge::Right));
    assert_eq!(view.window_grab_at(at(292, 150)), right);
    Ok(())
}

#[test]
fn a_frame_smaller_than_its_bands_resizes_along_the_edges_of_the_quarter_pressed() -> TestResult {
    let mut view = resizable_view(|ui| {
        let smaller_than_its_bands = Modifier::new().size(6.dp(), 6.dp()).padding(8.dp());
        let frame = smaller_than_its_bands.window_region(WindowRegion::Frame);
        ui.spacer(Dp::ZERO, Dp::ZERO, frame);
    });
    advance(&mut Scene::default(), &mut view, WINDOW_SIZE, 0)?;
    let points = [
        (at(1, 1), ResizeEdge::TopLeft),
        (at(5, 1), ResizeEdge::TopRight),
        (at(5, 5), ResizeEdge::BottomRight),
        (at(1, 5), ResizeEdge::BottomLeft),
    ];
    for (point, edge) in points {
        assert_eq!(view.window_grab_at(point), Some(WindowGrab::Resize(edge)));
    }
    Ok(())
}

#[test]
fn a_press_on_content_laid_over_the_frame_margin_is_not_a_resize() -> TestResult {
    let mut view = resizable_view(|ui| {
        ui.layout(Axis::Vertical, window_frame(), |ui| {
            let over_the_margin = Modifier::new().offset(-8.dp(), -8.dp());
            ui.spacer(40.dp(), 40.dp(), over_the_margin.on_activate(|_| {}));
        });
    });
    advance(&mut Scene::default(), &mut view, WINDOW_SIZE, 0)?;
    assert_eq!(view.window_grab_at(at(2, 2)), None);
    let beside_the_content = Some(WindowGrab::Resize(ResizeEdge::Left));
    assert_eq!(view.window_grab_at(at(2, 150)), beside_the_content);
    Ok(())
}

#[test]
fn while_a_modal_is_open_the_window_frame_still_resizes() -> TestResult {
    let open = State::new(false);
    let modal = open.clone();
    let mut view = resizable_view(move |ui| {
        ui.layout(Axis::Vertical, window_frame(), |ui| {
            if modal.get() {
                ui.layout(Axis::Vertical, Modifier::new().modal(), |ui| {
                    ui.spacer(40.dp(), 40.dp(), Modifier::new());
                });
            }
        });
    });
    let mut scene = Scene::default();
    advance(&mut scene, &mut view, WINDOW_SIZE, 0)?;
    let (in_margin, left) = (at(2, 150), Some(WindowGrab::Resize(ResizeEdge::Left)));
    assert_eq!(view.window_grab_at(in_margin), left);
    open.set(true);
    advance(&mut scene, &mut view, WINDOW_SIZE, 16)?;
    assert_eq!(view.window_grab_at(in_margin), left);
    Ok(())
}

#[test]
fn the_resize_cursor_of_an_offered_frame_margin_wins_over_the_cursors_of_nodes_under_the_pointer()
-> TestResult {
    let mut view = resizable_view(|ui| {
        let listener = (Modifier::new().fill_max_width().fill_max_height())
            .on_pointer(|_| {})
            .cursor(Cursor::Default);
        ui.layout(Axis::Vertical, listener, |ui| {
            ui.spacer(Dp::ZERO, Dp::ZERO, window_frame().cursor(Cursor::Text));
        });
    });
    advance(&mut Scene::default(), &mut view, WINDOW_SIZE, 0)?;
    view.input(InputEvent::Move(at(498, 298)));
    assert_eq!(
        view.cursor(),
        ShownCursor::Own(Cursor::Resize(ResizeEdge::BottomRight))
    );
    view.input(InputEvent::Move(at(250, 150)));
    assert_eq!(view.cursor(), ShownCursor::Own(Cursor::Text));
    Ok(())
}

#[test]
fn a_node_dragged_into_an_offered_frame_margin_keeps_its_cursor_over_the_resize_cursor()
-> TestResult {
    let mut view = resizable_view(|ui| {
        ui.layout(Axis::Vertical, window_frame(), |ui| {
            let handle = (Modifier::new().on_drag(Axis::Horizontal, |_| {}))
                .cursor(Cursor::Resize(ResizeEdge::Right));
            ui.spacer(40.dp(), 40.dp(), handle);
        });
    });
    advance(&mut Scene::default(), &mut view, WINDOW_SIZE, 0)?;
    let (handle, corner) = (at(28, 28), at(498, 298));
    view.input(InputEvent::Move(handle));
    view.input(InputEvent::Press(handle));
    view.input(InputEvent::Move(corner));
    let corner_grab = WindowGrab::Resize(ResizeEdge::BottomRight);
    assert_eq!(view.window_grab_at(corner), Some(corner_grab));
    assert_eq!(
        view.cursor(),
        ShownCursor::Own(Cursor::Resize(ResizeEdge::Right))
    );
    view.input(InputEvent::Release(corner));
    assert_eq!(
        view.cursor(),
        ShownCursor::Own(Cursor::Resize(ResizeEdge::BottomRight))
    );
    Ok(())
}

#[test]
fn the_pointer_over_an_offered_frame_margin_shows_the_resize_cursor_of_its_edge() -> TestResult {
    let mut view = View::new(crate::platform::fixture::facts(), |ui| {
        ui.spacer(Dp::ZERO, Dp::ZERO, window_frame());
    });
    advance(&mut Scene::default(), &mut view, WINDOW_SIZE, 0)?;
    let (in_corner, in_content) = (at(498, 298), at(250, 150));
    view.input(InputEvent::Move(in_corner));
    assert_eq!(view.window_grab_at(in_corner), None);
    assert_eq!(view.cursor(), ShownCursor::Own(Cursor::Default));
    provide_window_offering(&view, WindowCapabilities::new([WindowControl::Resize]));
    let corner = ResizeEdge::BottomRight;
    let offered = Some(WindowGrab::Resize(corner));
    assert_eq!(view.window_grab_at(in_corner), offered);
    assert_eq!(view.cursor(), ShownCursor::Own(Cursor::Resize(corner)));
    view.input(InputEvent::Move(in_content));
    assert_eq!(view.cursor(), ShownCursor::Own(Cursor::Default));
    view.input(InputEvent::Move(in_corner));
    view.input(InputEvent::Leave);
    assert_eq!(view.cursor(), ShownCursor::Own(Cursor::Default));
    Ok(())
}
