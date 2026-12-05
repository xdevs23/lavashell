// SPDX-License-Identifier: GPL-3.0-only
use super::{APP_ID, SIXTY_HERTZ, TestError, TestResult, app_with_window_size};
use crate::{HostScript, RecordedFrames, ScriptedSetup, TestPlatform};
use lavashell_core::prelude::{Density, Dp, DpExt, Modifier, Rect, Size, Ui, constant};
use lavashell_core::units::PositiveDp;
use lavashell_runtime::window::Window;
use lavashell_runtime::{App, run};
use lavashell_test_platform_stand_ins::NoBackend;
use std::cell::RefCell;
use std::rc::Rc;

const FOUR_THIRDS: Density = constant!(Density::from_ratio(4.0, 3.0));
const FILLING_SPACER: &str = "filling spacer";

fn compose_filling_spacer(ui: &mut Ui) {
    let filling = Modifier::new()
        .fill_max_width()
        .fill_max_height()
        .tag(FILLING_SPACER);
    ui.spacer(Dp::ZERO, Dp::ZERO, filling);
}

fn lay_out_filling_spacer(app: App) -> Result<(Vec<Option<Rect>>, RecordedFrames), TestError> {
    let bounds = Rc::new(RefCell::new(Vec::new()));
    let seen = Rc::clone(&bounds);
    let app = app.view_observer(move |_, _, _, view| {
        seen.borrow_mut().push(view.bounds_of(&FILLING_SPACER));
    });
    let script = HostScript::new(FOUR_THIRDS).record_until_rest(SIXTY_HERTZ);
    let (ran, frames) = script.serve(|host| {
        run::<TestPlatform<NoBackend>>(app, crate::registered_store(), |registered| ScriptedSetup {
            host,
            registered,
        })
    });
    ran?;
    Ok((bounds.take(), frames?))
}

#[test]
fn a_window_lays_out_at_exactly_the_requested_size_without_drawing_a_frame() -> TestResult {
    let size = Size::new(1366.dp(), 768.dp());
    let app = app_with_window_size(size, compose_filling_spacer)?;
    let (bounds, frames) = lay_out_filling_spacer(app)?;
    assert_eq!(bounds, [Some(Rect::from_size(size))]);
    assert!(frames.frames().is_empty());
    Ok(())
}

#[test]
fn a_window_without_a_set_size_lays_out_its_filling_view_at_its_opening_size() -> TestResult {
    let width = constant!(PositiveDp::try_new(Dp::new(640.0)));
    let height = constant!(PositiveDp::try_new(Dp::new(480.0)));
    let window = Window::new("test", APP_ID).opening_size(width, height);
    let mut app = App::new().facts(lavashell_test_fixtures::facts());
    app.window(window, compose_filling_spacer)?;
    let (bounds, _frames_are_not_what_this_test_checks) = lay_out_filling_spacer(app)?;
    let opening = Size::new(640.dp(), 480.dp());
    assert_eq!(bounds, [Some(Rect::from_size(opening))]);
    Ok(())
}
