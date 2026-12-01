// SPDX-License-Identifier: GPL-3.0-only
use super::*;
use crate::geometry::{Size, Viewport};
use crate::local::LocalReport;
use crate::platform::fixture::facts;
use crate::scene::TextStyle;
use crate::test_error::{TestError, TestResult};
use crate::units::{Density, Dp, DpExt};
use crate::view::test_scene::{Scene, advance_with};
use crate::view::{TextMeasurer, View};
use std::cell::RefCell;
use std::rc::Rc;

const WINDOW: Viewport = Viewport::new(Size::new(Dp::new(100.0), Dp::new(100.0)), Density::ONE);

type PressControls = [Option<WindowControl>; 3];

const DEFAULT_CONTROLS: PressControls = [
    Some(WindowControl::Maximize),
    Some(WindowControl::WindowMenu),
    None,
];

struct NoText;

impl TextMeasurer for NoText {
    fn measure(&mut self, _: &str, style: &TextStyle<Dp>, _: Dp) -> Size {
        Size::new(0.dp(), style.size)
    }
}

struct ReadControls {
    view: View,
    scene: Scene,
    seen: Rc<RefCell<Vec<PressControls>>>,
}

impl ReadControls {
    fn new() -> Self {
        let seen = Rc::new(RefCell::new(Vec::new()));
        let record = Rc::clone(&seen);
        Self {
            view: View::new(facts(), move |ui| {
                (record.borrow_mut())
                    .push(DragRegionPress::ALL.map(|press| ui.local(press.control())));
            }),
            scene: Scene::default(),
            seen,
        }
    }

    fn frame(&mut self) -> Result<Vec<PressControls>, TestError> {
        advance_with(&mut self.scene, &mut self.view, WINDOW, &mut NoText)?;
        Ok(self.seen.take())
    }
}

#[test]
fn presses_no_host_reported_maximize_open_the_window_menu_and_do_nothing_in_turn() -> TestResult {
    let mut controls = ReadControls::new();
    assert_eq!(controls.frame()?, [DEFAULT_CONTROLS]);
    Ok(())
}

#[test]
fn a_press_reported_without_a_control_does_nothing_until_the_host_withdraws_it() -> TestResult {
    let mut controls = ReadControls::new();
    LocalReport::value(DragRegionPress::DoublePress.control(), None).provide_to(&controls.view);
    assert_eq!(
        controls.frame()?,
        [[None, Some(WindowControl::WindowMenu), None]]
    );
    LocalReport::withdrawn(DragRegionPress::DoublePress.control()).provide_to(&controls.view);
    assert_eq!(controls.frame()?, [DEFAULT_CONTROLS]);
    Ok(())
}

#[test]
fn a_control_reported_for_one_press_leaves_the_other_presses_as_they_were() -> TestResult {
    let mut controls = ReadControls::new();
    let minimize = Some(WindowControl::Minimize);
    LocalReport::value(DragRegionPress::Tertiary.control(), minimize).provide_to(&controls.view);
    assert_eq!(
        controls.frame()?,
        [[
            Some(WindowControl::Maximize),
            Some(WindowControl::WindowMenu),
            minimize
        ]]
    );
    Ok(())
}
