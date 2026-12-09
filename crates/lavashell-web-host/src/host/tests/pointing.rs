// SPDX-License-Identifier: GPL-3.0-only
use super::*;

#[test]
fn a_press_enters_presses_and_captures_the_pointer() -> TestResult {
    let mut hosting = Hosting::shown()?;
    let surface = hosting.surface;
    assert_eq!(
        hosting.mouse(PointerPhase::Down, 1)?,
        [
            Seen::Device(DeviceEvent::PointerEnter {
                pointer: MOUSE,
                surface,
                at: at()
            }),
            Seen::Device(DeviceEvent::Button {
                pointer: MOUSE,
                button: PointerButton::Primary,
                state: PressState::Pressed,
                at: at(),
                time: input_time_at_millis(5),
                serial: InputSerial(0),
            }),
            Seen::Browser(BrowserCommand::CapturePointer(1)),
        ]
    );
    Ok(())
}

#[test]
fn pointing_without_a_shown_surface_reports_nothing() -> TestResult {
    let mut hosting = Hosting::laid_out()?;
    assert_eq!(hosting.mouse(PointerPhase::Down, 1)?, []);
    Ok(())
}

#[test]
fn a_wheel_scrolls_by_its_unit() -> TestResult {
    let mut hosting = Hosting::shown()?;
    let surface = hosting.surface;
    let wheel = |delta_mode| WheelInput {
        x: 10.0,
        y: 20.0,
        delta_x: 0.0,
        delta_y: 3.0,
        delta_mode,
        control: false,
    };
    let scrolled = |delta_y| {
        Seen::Device(DeviceEvent::Axis {
            pointer: MOUSE,
            at: at(),
            delta: Point::new(Dp::new(0.0), Dp::new(delta_y)),
        })
    };
    assert_eq!(
        wheeled(&mut hosting, &wheel(DeltaMode::Line)),
        [
            Seen::Device(DeviceEvent::PointerEnter {
                pointer: MOUSE,
                surface,
                at: at()
            }),
            scrolled(60.0),
        ]
    );
    assert_eq!(
        wheeled(&mut hosting, &wheel(DeltaMode::Pixel)),
        [scrolled(3.0)]
    );
    assert_eq!(
        wheeled(&mut hosting, &wheel(DeltaMode::Page)),
        [scrolled(900.0)]
    );
    let still = WheelInput {
        delta_y: 0.0,
        ..wheel(DeltaMode::Line)
    };
    let handling = hosting.host.wheel(&still);
    assert_eq!(
        (seen(handling.outputs), handling.default_action),
        (Vec::new(), DefaultAction::Run)
    );
    Ok(())
}

fn wheeled(hosting: &mut Hosting, input: &WheelInput) -> Vec<Seen> {
    let handling = hosting.host.wheel(input);
    assert_eq!(handling.default_action, DefaultAction::Prevent);
    seen(handling.outputs)
}

#[test]
fn a_wheel_with_control_zooms_the_page_instead_of_scrolling() -> TestResult {
    let mut hosting = Hosting::shown()?;
    let pinch = WheelInput {
        x: 10.0,
        y: 20.0,
        delta_x: 0.0,
        delta_y: -2.5,
        delta_mode: DeltaMode::Pixel,
        control: true,
    };
    let handling = hosting.host.wheel(&pinch);
    assert_eq!(
        (seen(handling.outputs), handling.default_action),
        (Vec::new(), DefaultAction::Run)
    );
    Ok(())
}
