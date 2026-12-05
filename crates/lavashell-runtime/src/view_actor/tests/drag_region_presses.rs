// SPDX-License-Identifier: GPL-3.0-only
use super::*;
use lavashell_core::FlagSet;
use lavashell_core::geometry::{Point, Size, Viewport};
use lavashell_core::local::LocalReport;
use lavashell_core::platform::DOUBLE_PRESS;
use lavashell_core::prelude::Modifier;
use lavashell_core::ui::PointerButton;
use lavashell_core::units::{Density, Dp};
use lavashell_core::view::View;
use lavashell_core::view::frame_into;
use lavashell_core::window::{
    DragRegionPress, WindowCapabilities, WindowControl, WindowRegion, WindowState,
};
use lavashell_platform::{
    DeviceEvent, InputSerial, PointerDevice, PointerPress, PressState, SurfaceEvent,
    WindowControlRequest,
};
use lavashell_test_fixtures::{NoText, RecordedScene, WithoutFailures, input_time_at_millis};

const MOUSE: PointerDevice = PointerDevice(1);
const IN_BAR: Point = Point::new(Dp::new(30.0), Dp::new(20.0));
const REPORTED_DOUBLE_PRESS: Duration = Duration::from_millis(400);
const APART: u64 = 100;
const LONG_AFTER: u64 = 1_000;

fn configured(surface: SurfaceId, window: WindowState) -> PlatformEvent {
    PlatformEvent::Surface(
        surface,
        SurfaceEvent::Configured {
            width: None,
            height: None,
            token: None,
            window: Some(window),
        },
    )
}

fn offering(capabilities: WindowCapabilities) -> WindowState {
    WindowState {
        capabilities,
        ..WindowState::default()
    }
}

fn window_controls(requests: Vec<PlatformRequest>) -> Vec<WindowControlRequest> {
    (requests.into_iter())
        .filter_map(|request| match request {
            PlatformRequest::WindowControl(control) => Some(control),
            _ => None,
        })
        .collect()
}

struct RunningTitleBar {
    surface: SurfaceId,
    views: Views,
    millis: u64,
    serial: u64,
    context_requests: Rc<RefCell<Vec<Point>>>,
}

impl RunningTitleBar {
    fn start(window: WindowState) -> Result<Self, TestError> {
        let size = Size::new(Dp::new(100.0), Dp::new(100.0));
        let context_requests = Rc::new(RefCell::new(Vec::new()));
        let recorded = Rc::clone(&context_requests);
        let mut view = View::new(PlatformFacts::default(), move |ui| {
            let recorded = Rc::clone(&recorded);
            let context = Modifier::new().on_context(move |request| {
                recorded.borrow_mut().push(request.position);
            });
            ui.spacer(size.width, size.height, context);
            let bar = Modifier::new().window_region(WindowRegion::Drag);
            ui.spacer(size.width, Dp::new(40.0), bar);
        });
        let viewport = Viewport::new(size, Density::ONE);
        (frame_into(
            &mut view,
            viewport,
            &mut NoText,
            &mut RecordedScene::default(),
        ))
        .without_failures()?;
        let described = Window::new("notes", "test.app").size(size.width, size.height);
        let surfaces = vec![SurfaceSetup::Window(described, Box::new(view))];
        let mut views = views_of(surfaces, Capability::ALL)?;
        let surface = window_surface()?;
        let entered = PlatformEvent::Device(DeviceEvent::PointerEnter {
            pointer: MOUSE,
            surface,
            at: IN_BAR,
        });
        let reported = LocalReport::value(&DOUBLE_PRESS, REPORTED_DOUBLE_PRESS);
        let events = [
            PlatformEvent::Local(reported),
            configured(surface, window),
            entered,
        ];
        let _requests_of_the_opened_window = views.step(events)?;
        Ok(Self {
            surface,
            views,
            millis: 0,
            serial: 0,
            context_requests,
        })
    }

    fn report(&mut self, report: LocalReport) -> Result<(), TestError> {
        let _requests_of_a_report = self.views.step([PlatformEvent::Local(report)])?;
        Ok(())
    }

    fn configure(&mut self, window: WindowState) -> Result<(), TestError> {
        let _requests_of_a_configure = self.views.step([configured(self.surface, window)])?;
        Ok(())
    }

    fn click_after(
        &mut self,
        millis: u64,
        button: PointerButton,
    ) -> Result<Vec<WindowControlRequest>, TestError> {
        self.click_at_after(millis, button, IN_BAR)
    }

    fn click_at_after(
        &mut self,
        millis: u64,
        button: PointerButton,
        at: Point,
    ) -> Result<Vec<WindowControlRequest>, TestError> {
        self.millis += millis;
        self.serial += 1;
        let event = |state| {
            PlatformEvent::Device(DeviceEvent::Button {
                pointer: MOUSE,
                button,
                state,
                at,
                time: input_time_at_millis(self.millis),
                serial: InputSerial(self.serial),
            })
        };
        let clicked = [event(PressState::Pressed), event(PressState::Released)];
        Ok(window_controls(self.views.step(clicked)?))
    }

    fn second_click_of_a_double_click(&mut self) -> Result<Vec<WindowControlRequest>, TestError> {
        self.second_click_of_a_double_click_at(IN_BAR)
    }

    fn second_click_of_a_double_click_at(
        &mut self,
        at: Point,
    ) -> Result<Vec<WindowControlRequest>, TestError> {
        let first = self.click_after(LONG_AFTER, PointerButton::Primary)?;
        assert_eq!(first, [self.begin_move()]);
        self.click_at_after(APART, PointerButton::Primary, at)
    }

    fn context_requests(&self) -> Vec<Point> {
        self.context_requests.borrow().clone()
    }

    fn press(&self) -> PointerPress {
        PointerPress {
            pointer: MOUSE,
            serial: InputSerial(self.serial),
        }
    }

    fn begin_move(&self) -> WindowControlRequest {
        WindowControlRequest::BeginMove {
            surface: self.surface,
            press: self.press(),
        }
    }

    fn set_maximized(&self, maximized: bool) -> WindowControlRequest {
        WindowControlRequest::SetMaximized {
            surface: self.surface,
            maximized,
        }
    }

    fn minimize(&self) -> WindowControlRequest {
        WindowControlRequest::Minimize {
            surface: self.surface,
        }
    }
}

#[test]
fn a_double_click_on_a_drag_region_moves_the_window_and_then_toggles_maximize() -> TestResult {
    let mut bar = RunningTitleBar::start(offering(WindowCapabilities::all()))?;
    let second = bar.second_click_of_a_double_click()?;
    assert_eq!(second, [bar.set_maximized(true)]);
    bar.configure(WindowState {
        maximized: true,
        ..offering(WindowCapabilities::all())
    })?;
    let second = bar.second_click_of_a_double_click()?;
    assert_eq!(second, [bar.set_maximized(false)]);
    Ok(())
}

#[test]
fn without_a_reported_slop_clicks_a_few_dp_apart_pair_and_clicks_farther_apart_do_not() -> TestResult
{
    let mut bar = RunningTitleBar::start(offering(WindowCapabilities::all()))?;
    let near = Point::new(IN_BAR.x + Dp::new(3.0), IN_BAR.y);
    assert_eq!(
        bar.second_click_of_a_double_click_at(near)?,
        [bar.set_maximized(true)]
    );
    let far = Point::new(IN_BAR.x + Dp::new(6.0), IN_BAR.y);
    let second = bar.second_click_of_a_double_click_at(far)?;
    assert_eq!(second, [bar.begin_move()]);
    Ok(())
}

#[test]
fn a_right_click_on_a_drag_region_opens_the_window_menu_with_the_serial_of_its_press() -> TestResult
{
    let mut bar = RunningTitleBar::start(offering(WindowCapabilities::all()))?;
    let clicked = bar.click_after(LONG_AFTER, PointerButton::Secondary)?;
    let menu = WindowControlRequest::ShowMenu {
        surface: window_surface()?,
        press: bar.press().into(),
        at: IN_BAR,
    };
    assert_eq!(clicked, [menu]);
    assert_eq!(bar.context_requests(), []);
    Ok(())
}

#[test]
fn a_right_click_on_a_drag_region_without_a_reported_control_reaches_the_view_as_a_context_request()
-> TestResult {
    let mut bar = RunningTitleBar::start(offering(WindowCapabilities::all()))?;
    bar.report(LocalReport::value(
        DragRegionPress::Secondary.control(),
        None,
    ))?;
    assert_eq!(bar.click_after(LONG_AFTER, PointerButton::Secondary)?, []);
    assert_eq!(bar.context_requests(), [IN_BAR]);
    Ok(())
}

#[test]
fn a_middle_click_on_a_drag_region_does_nothing_until_the_host_reports_a_control_for_it()
-> TestResult {
    let mut bar = RunningTitleBar::start(offering(WindowCapabilities::all()))?;
    assert_eq!(bar.click_after(LONG_AFTER, PointerButton::Tertiary)?, []);
    let reported = Some(WindowControl::Minimize);
    bar.report(LocalReport::value(
        DragRegionPress::Tertiary.control(),
        reported,
    ))?;
    let clicked = bar.click_after(LONG_AFTER, PointerButton::Tertiary)?;
    assert_eq!(clicked, [bar.minimize()]);
    Ok(())
}

#[test]
fn the_double_press_time_and_the_controls_the_host_reports_change_clicks_on_a_running_window()
-> TestResult {
    let mut bar = RunningTitleBar::start(offering(WindowCapabilities::all()))?;
    let shorter_than_apart = Duration::from_millis(APART / 2);
    bar.report(LocalReport::value(&DOUBLE_PRESS, shorter_than_apart))?;
    let second = bar.second_click_of_a_double_click()?;
    assert_eq!(second, [bar.begin_move()]);
    bar.report(LocalReport::value(&DOUBLE_PRESS, REPORTED_DOUBLE_PRESS))?;
    let double = DragRegionPress::DoublePress.control();
    bar.report(LocalReport::value(double, Some(WindowControl::Minimize)))?;
    assert_eq!(bar.second_click_of_a_double_click()?, [bar.minimize()]);
    let secondary = DragRegionPress::Secondary.control();
    bar.report(LocalReport::value(secondary, Some(WindowControl::Maximize)))?;
    let clicked = bar.click_after(LONG_AFTER, PointerButton::Secondary)?;
    assert_eq!(clicked, [bar.set_maximized(true)]);
    bar.report(LocalReport::value(double, None))?;
    let second = bar.second_click_of_a_double_click()?;
    assert_eq!(second, [bar.begin_move()]);
    Ok(())
}

#[test]
fn clicks_on_a_drag_region_whose_controls_the_window_does_not_offer_only_move_it() -> TestResult {
    let only_move = offering(WindowCapabilities::new([WindowControl::Move]));
    let mut bar = RunningTitleBar::start(only_move)?;
    let second = bar.second_click_of_a_double_click()?;
    assert_eq!(second, [bar.begin_move()]);
    assert_eq!(bar.click_after(LONG_AFTER, PointerButton::Secondary)?, []);
    assert_eq!(bar.context_requests(), [IN_BAR]);
    let reported = Some(WindowControl::Minimize);
    bar.report(LocalReport::value(
        DragRegionPress::Tertiary.control(),
        reported,
    ))?;
    assert_eq!(bar.click_after(LONG_AFTER, PointerButton::Tertiary)?, []);
    Ok(())
}
