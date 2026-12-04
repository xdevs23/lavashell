// SPDX-License-Identifier: GPL-3.0-only
use super::*;
use crate::geometry::Axis;
use crate::window::{
    WindowCapabilities, WindowControl, WindowRegion, WindowRequest, WindowRequestQueue, WindowState,
};
use lavashell_enum_values::FlagSet;

const MARGIN: Dp = Dp::new(8.0);

fn alt_with(key: Key) -> Shortcut {
    Shortcut {
        key,
        control: false,
        shift: false,
        alt: true,
    }
}

fn alt_space() -> InputEvent {
    InputEvent::Shortcut(alt_with(Key::Space))
}

fn floating(capabilities: WindowCapabilities) -> WindowState {
    WindowState {
        capabilities,
        ..WindowState::default()
    }
}

fn offering_all() -> WindowState {
    floating(WindowCapabilities::all())
}

fn menu_inside_margin() -> WindowRequest {
    WindowRequest::ShowMenu(Point::new(MARGIN, MARGIN))
}

fn frame_with_margin() -> Modifier {
    (Modifier::new().fill_max_width().fill_max_height())
        .padding(MARGIN)
        .window_region(WindowRegion::Frame)
}

struct MenuWindow {
    view: View,
    requests: WindowRequestQueue,
}

impl MenuWindow {
    fn framed(window: WindowState) -> Result<Self, TestError> {
        Self::composed(window, |ui| {
            ui.layout(Axis::Vertical, frame_with_margin(), |_| {});
        })
    }

    fn composed(
        window: WindowState,
        compose: impl FnMut(&mut Ui) + 'static,
    ) -> Result<Self, TestError> {
        let mut view = View::new(crate::platform::fixture::facts(), compose);
        let requests = WindowRequestQueue::default();
        view.provide_window(requests.handle(window, None));
        advance(&mut Scene::default(), &mut view, WINDOW_SIZE, 0)?;
        Ok(Self { view, requests })
    }

    fn input(&mut self, inputs: impl IntoIterator<Item = InputEvent>) -> Vec<WindowRequest> {
        for input in inputs {
            self.view.input(input);
        }
        self.requests.take()
    }
}

#[test]
fn alt_and_space_request_the_window_menu_at_the_corner_inside_the_resize_margin() -> TestResult {
    let mut window = MenuWindow::framed(offering_all())?;
    assert_eq!(window.input([alt_space()]), [menu_inside_margin()]);
    Ok(())
}

#[test]
fn without_a_frame_region_alt_and_space_request_the_window_menu_at_the_corner_of_the_view()
-> TestResult {
    let mut window = MenuWindow::composed(offering_all(), |ui| {
        ui.spacer(40.dp(), 30.dp(), Modifier::new());
    })?;
    let corner = WindowRequest::ShowMenu(Point::new(Dp::ZERO, Dp::ZERO));
    assert_eq!(window.input([alt_space()]), [corner]);
    Ok(())
}

#[test]
fn alt_and_space_request_nothing_from_a_window_that_does_not_offer_the_window_menu() -> TestResult {
    let without_menu = WindowCapabilities::new([WindowControl::Move, WindowControl::Maximize]);
    let mut window = MenuWindow::framed(floating(without_menu))?;
    assert_eq!(window.input([alt_space()]), []);
    Ok(())
}

#[test]
fn space_alone_space_with_other_modifiers_and_other_keys_with_alt_request_nothing() -> TestResult {
    let mut window = MenuWindow::framed(offering_all())?;
    let others = [
        InputEvent::Key {
            key: Key::Space,
            shift: false,
        },
        InputEvent::Shortcut(Shortcut {
            control: true,
            ..alt_with(Key::Space)
        }),
        InputEvent::Shortcut(alt_with(Key::Space).shift()),
        InputEvent::Shortcut(Shortcut::control(Key::Space)),
        InputEvent::Shortcut(alt_with(Key::Enter)),
        InputEvent::Shortcut(alt_with(Key::Character(' '))),
        InputEvent::KeyRelease(Key::Space),
    ];
    assert_eq!(window.input(others), []);
    Ok(())
}

#[test]
fn alt_and_space_held_down_request_the_window_menu_once_until_space_is_released() -> TestResult {
    let mut window = MenuWindow::framed(offering_all())?;
    let repeated = [alt_space(), alt_space(), alt_space()];
    assert_eq!(window.input(repeated), [menu_inside_margin()]);
    let released_and_pressed_again = [InputEvent::KeyRelease(Key::Space), alt_space()];
    assert_eq!(
        window.input(released_and_pressed_again),
        [menu_inside_margin()]
    );
    Ok(())
}

#[test]
fn a_window_that_loses_focus_while_space_is_held_requests_the_menu_on_the_next_press() -> TestResult
{
    let mut window = MenuWindow::framed(offering_all())?;
    assert_eq!(window.input([alt_space()]), [menu_inside_margin()]);
    let focused_again = [
        InputEvent::WindowFocus(false),
        InputEvent::WindowFocus(true),
        alt_space(),
    ];
    assert_eq!(window.input(focused_again), [menu_inside_margin()]);
    Ok(())
}

#[test]
fn a_press_the_window_refuses_leaves_space_free_for_the_next_press() -> TestResult {
    let only_move = floating(WindowCapabilities::new([WindowControl::Move]));
    let mut window = MenuWindow::framed(only_move)?;
    assert_eq!(window.input([alt_space()]), []);
    (window.view).provide_window(window.requests.handle(offering_all(), None));
    assert_eq!(window.input([alt_space()]), [menu_inside_margin()]);
    Ok(())
}

#[test]
fn a_focused_node_that_takes_alt_and_space_keeps_them_from_the_window_menu() -> TestResult {
    let takes = State::new(true);
    let taking = takes.clone();
    let seen = State::new(0);
    let counted = seen.clone();
    let mut window = MenuWindow::composed(offering_all(), move |ui| {
        let (taking, counted) = (taking.clone(), counted.clone());
        let keys = Modifier::new().focusable(true).on_key(move |shortcut| {
            counted.update(|seen| *seen += 1);
            shortcut == alt_with(Key::Space) && taking.get()
        });
        ui.layout(Axis::Vertical, frame_with_margin(), |ui| {
            ui.spacer(40.dp(), 30.dp(), keys);
        });
    })?;
    let tab = InputEvent::Key {
        key: Key::Tab,
        shift: false,
    };
    assert_eq!(window.input([tab, alt_space()]), []);
    assert_eq!(seen.get(), 1);
    takes.set(false);
    let released = [InputEvent::KeyRelease(Key::Space), alt_space()];
    assert_eq!(window.input(released), [menu_inside_margin()]);
    assert_eq!(seen.get(), 2);
    Ok(())
}

#[test]
fn a_shortcut_the_view_binds_to_alt_and_space_takes_them_before_the_window_menu() -> TestResult {
    let pressed = State::new(0);
    let counted = pressed.clone();
    let mut window = MenuWindow::composed(offering_all(), move |ui| {
        let counted = counted.clone();
        ui.on_shortcut(alt_with(Key::Space), move || {
            counted.update(|pressed| *pressed += 1);
        });
        ui.layout(Axis::Vertical, frame_with_margin(), |_| {});
    })?;
    assert_eq!(window.input([alt_space()]), []);
    assert_eq!(pressed.get(), 1);
    Ok(())
}

#[test]
fn alt_and_space_in_a_focused_text_field_request_the_window_menu_without_typing() -> TestResult {
    let value = State::new(String::new());
    let shown = value.clone();
    let mut window = MenuWindow::composed(offering_all(), move |ui| {
        let changed = shown.clone();
        let field = Modifier::new().size(100.dp(), 30.dp());
        ui.layout(Axis::Vertical, frame_with_margin(), |ui| {
            ui.text_input(shown.get(), TextFieldOptions::default(), field, move |v| {
                changed.set(v);
            });
        });
    })?;
    press_and_release_at(&mut window.view, Point::new(12.dp(), 12.dp()));
    assert_eq!(window.input([alt_space()]), [menu_inside_margin()]);
    assert_eq!(value.get(), "");
    Ok(())
}

#[test]
fn alt_and_space_request_the_window_menu_while_a_modal_is_open() -> TestResult {
    let mut window = MenuWindow::composed(offering_all(), |ui| {
        ui.layout(Axis::Vertical, frame_with_margin(), |ui| {
            ui.spacer(40.dp(), 40.dp(), Modifier::new().modal());
        });
    })?;
    assert_eq!(window.input([alt_space()]), [menu_inside_margin()]);
    Ok(())
}
