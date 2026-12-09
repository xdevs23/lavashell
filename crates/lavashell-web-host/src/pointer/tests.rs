// SPDX-License-Identifier: GPL-3.0-only
use super::*;
use crate::test_error::TestResult;
use lavashell_core::units::Dp;
use lavashell_platform::InputSerial;
use lavashell_test_fixtures::{input_time_at_millis, issued_surface_id};

const MOUSE: PointerDevice = PointerDevice(7);

struct Pointing {
    translator: PointerTranslator,
    serials: InputSerials,
    surface: SurfaceId,
}

impl Pointing {
    fn new() -> Result<Self, IdsExhausted> {
        Ok(Self {
            translator: PointerTranslator::new(MOUSE),
            serials: InputSerials::default(),
            surface: issued_surface_id(0)?,
        })
    }

    fn send(
        &mut self,
        device: PointerType,
        phase: PointerPhase,
        buttons: u16,
        id: i32,
    ) -> Result<PointerOutcome, IdsExhausted> {
        let input = PointerInput {
            id,
            device,
            phase,
            buttons,
            x: 10.0,
            y: 20.0,
            time: DomTimestamp(5.0),
        };
        self.translator
            .translate(&input, &[], self.surface, &mut self.serials)
    }

    fn mouse(
        &mut self,
        phase: PointerPhase,
        buttons: u16,
    ) -> Result<Vec<DeviceEvent>, IdsExhausted> {
        Ok(self.send(PointerType::Mouse, phase, buttons, 1)?.events)
    }
}

fn at() -> Point {
    Point::new(Dp::new(10.0), Dp::new(20.0))
}

fn button(button: PointerButton, state: PressState, serial: u64) -> DeviceEvent {
    DeviceEvent::Button {
        pointer: MOUSE,
        button,
        state,
        at: at(),
        time: input_time_at_millis(5),
        serial: InputSerial(serial),
    }
}

fn touch(point: i32, kind: PointerKind) -> TouchSample {
    TouchSample {
        id: TouchId { seat: 0, point },
        at: at(),
        kind,
        time: input_time_at_millis(5),
    }
}

#[test]
fn the_pointer_type_reads_the_dom_device_names() {
    assert_eq!("mouse".parse(), Ok(PointerType::Mouse));
    assert_eq!("pen".parse(), Ok(PointerType::Pen));
    assert_eq!("touch".parse(), Ok(PointerType::Touch));
    assert_eq!(
        "".parse::<PointerType>(),
        Err(UnknownPointerType(String::new()))
    );
}

#[test]
fn the_mouse_enters_the_surface_once_and_then_moves() -> TestResult {
    let mut pointing = Pointing::new()?;
    let surface = pointing.surface;
    assert_eq!(
        pointing.mouse(PointerPhase::Enter, 0)?,
        [DeviceEvent::PointerEnter {
            pointer: MOUSE,
            surface,
            at: at()
        }]
    );
    assert_eq!(
        pointing.mouse(PointerPhase::Move, 0)?,
        [DeviceEvent::PointerMotion {
            pointer: MOUSE,
            at: at()
        }]
    );
    assert_eq!(
        pointing.mouse(PointerPhase::Leave, 0)?,
        [DeviceEvent::PointerLeave { pointer: MOUSE }]
    );
    assert_eq!(pointing.mouse(PointerPhase::Leave, 0)?, []);
    Ok(())
}

#[test]
fn each_changed_button_bit_presses_or_releases_its_button() -> TestResult {
    let mut pointing = Pointing::new()?;
    assert_eq!(pointing.mouse(PointerPhase::Enter, 0)?.len(), 1);
    let pressed = pointing.send(PointerType::Mouse, PointerPhase::Down, 1, 4)?;
    assert_eq!(
        pressed,
        PointerOutcome {
            events: vec![button(PointerButton::Primary, PressState::Pressed, 0)],
            capture: Some(4),
        }
    );
    assert_eq!(
        pointing.send(PointerType::Mouse, PointerPhase::Move, 3, 4)?,
        PointerOutcome {
            events: vec![button(PointerButton::Secondary, PressState::Pressed, 1)],
            capture: None,
        }
    );
    assert_eq!(
        pointing.mouse(PointerPhase::Up, 2)?,
        [button(PointerButton::Primary, PressState::Released, 2)]
    );
    assert_eq!(
        pointing.mouse(PointerPhase::Up, 0)?,
        [button(PointerButton::Secondary, PressState::Released, 3)]
    );
    assert_eq!(
        pointing.mouse(PointerPhase::Down, 4 | 8)?,
        [
            button(PointerButton::Tertiary, PressState::Pressed, 4),
            button(PointerButton::Other, PressState::Pressed, 5),
        ]
    );
    Ok(())
}

#[test]
fn the_other_button_stays_held_until_every_bit_mapped_to_it_is_released() -> TestResult {
    let mut pointing = Pointing::new()?;
    assert_eq!(pointing.mouse(PointerPhase::Enter, 0)?.len(), 1);
    assert_eq!(
        pointing.mouse(PointerPhase::Down, 8)?,
        [button(PointerButton::Other, PressState::Pressed, 0)]
    );
    let moved_without_button_change = [DeviceEvent::PointerMotion {
        pointer: MOUSE,
        at: at(),
    }];
    for buttons in [8 | 16, 16, 16 | 32] {
        assert_eq!(
            pointing.mouse(PointerPhase::Move, buttons)?,
            moved_without_button_change,
            "{buttons}"
        );
    }
    assert_eq!(
        pointing.mouse(PointerPhase::Up, 0)?,
        [button(PointerButton::Other, PressState::Released, 1)]
    );
    Ok(())
}

#[test]
fn a_press_outside_the_surface_enters_it_before_pressing() -> TestResult {
    let mut pointing = Pointing::new()?;
    let surface = pointing.surface;
    assert_eq!(
        pointing.mouse(PointerPhase::Down, 1)?,
        [
            DeviceEvent::PointerEnter {
                pointer: MOUSE,
                surface,
                at: at()
            },
            button(PointerButton::Primary, PressState::Pressed, 0),
        ]
    );
    Ok(())
}

#[test]
fn a_cancelled_mouse_leaves_and_forgets_its_held_buttons() -> TestResult {
    let mut pointing = Pointing::new()?;
    assert_eq!(pointing.mouse(PointerPhase::Down, 1)?.len(), 2);
    assert_eq!(
        pointing.mouse(PointerPhase::Cancel, 1)?,
        [DeviceEvent::PointerLeave { pointer: MOUSE }]
    );
    let again = pointing.send(PointerType::Mouse, PointerPhase::Down, 1, 1)?;
    assert_eq!(again.capture, Some(1));
    assert_eq!(again.events.len(), 2);
    Ok(())
}

#[test]
fn an_unbounded_position_or_time_reports_nothing() -> TestResult {
    let mut pointing = Pointing::new()?;
    let surface = pointing.surface;
    let mut input = PointerInput {
        id: 1,
        device: PointerType::Mouse,
        phase: PointerPhase::Move,
        buttons: 0,
        x: f64::NAN,
        y: 0.0,
        time: DomTimestamp(1.0),
    };
    let outcome = pointing
        .translator
        .translate(&input, &[], surface, &mut pointing.serials)?;
    assert_eq!(outcome, PointerOutcome::default());
    input.x = 0.0;
    input.time = DomTimestamp(-1.0);
    let outcome = pointing
        .translator
        .translate(&input, &[], surface, &mut pointing.serials)?;
    assert_eq!(outcome, PointerOutcome::default());
    Ok(())
}

#[test]
fn every_finger_is_tracked_from_contact_until_it_lifts() -> TestResult {
    let mut pointing = Pointing::new()?;
    let surface = pointing.surface;
    let send = |pointing: &mut Pointing, phase, id| {
        pointing
            .send(PointerType::Touch, phase, 0, id)
            .map(|outcome| outcome.events)
    };
    assert_eq!(
        send(&mut pointing, PointerPhase::Down, 3)?,
        [DeviceEvent::TouchDown {
            surface,
            sample: touch(3, PointerKind::Finger)
        }]
    );
    assert_eq!(send(&mut pointing, PointerPhase::Down, 5)?.len(), 1);
    assert_eq!(send(&mut pointing, PointerPhase::Down, 5)?, []);
    assert_eq!(
        send(&mut pointing, PointerPhase::Move, 5)?,
        [DeviceEvent::TouchMotion(vec![TouchMotion {
            touches: vec![MovingTouch {
                id: TouchId { seat: 0, point: 5 },
                kind: PointerKind::Finger
            }],
            earlier: Vec::new(),
            latest: TouchFrame {
                time: input_time_at_millis(5),
                positions: vec![at()],
            },
        }])]
    );
    assert_eq!(
        send(&mut pointing, PointerPhase::Up, 3)?,
        [DeviceEvent::TouchUp(touch(3, PointerKind::Finger))]
    );
    assert_eq!(send(&mut pointing, PointerPhase::Move, 3)?, []);
    assert_eq!(
        send(&mut pointing, PointerPhase::Cancel, 5)?,
        [DeviceEvent::TouchCancel(TouchId { seat: 0, point: 5 })]
    );
    assert_eq!(send(&mut pointing, PointerPhase::Cancel, 5)?, []);
    assert_eq!(send(&mut pointing, PointerPhase::Enter, 9)?, []);
    Ok(())
}

#[test]
fn a_pen_touches_only_with_its_tip_or_eraser() -> TestResult {
    let mut pointing = Pointing::new()?;
    let surface = pointing.surface;
    let pen = |pointing: &mut Pointing, phase, buttons| {
        pointing
            .send(PointerType::Pen, phase, buttons, 2)
            .map(|outcome| outcome.events)
    };
    assert_eq!(pen(&mut pointing, PointerPhase::Move, 0)?, []);
    assert_eq!(pen(&mut pointing, PointerPhase::Down, 2)?, []);
    assert_eq!(
        pen(&mut pointing, PointerPhase::Down, 1)?,
        [DeviceEvent::TouchDown {
            surface,
            sample: touch(2, PointerKind::Pen)
        }]
    );
    assert_eq!(
        pen(&mut pointing, PointerPhase::Up, 0)?,
        [DeviceEvent::TouchUp(touch(2, PointerKind::Pen))]
    );
    assert_eq!(pen(&mut pointing, PointerPhase::Down, 32)?.len(), 1);
    Ok(())
}

#[test]
fn forgetting_the_surface_leaves_it_and_cancels_every_touch() -> TestResult {
    let mut pointing = Pointing::new()?;
    assert_eq!(pointing.mouse(PointerPhase::Enter, 0)?.len(), 1);
    for id in [8, 2] {
        assert_eq!(
            pointing
                .send(PointerType::Touch, PointerPhase::Down, 0, id)?
                .events
                .len(),
            1
        );
    }
    assert_eq!(
        pointing.translator.forget_surface(),
        [
            DeviceEvent::PointerLeave { pointer: MOUSE },
            DeviceEvent::TouchCancel(TouchId { seat: 0, point: 2 }),
            DeviceEvent::TouchCancel(TouchId { seat: 0, point: 8 }),
        ]
    );
    assert_eq!(pointing.translator.forget_surface(), []);
    Ok(())
}

#[test]
fn a_scroll_enters_the_surface_before_scrolling() -> TestResult {
    let mut pointing = Pointing::new()?;
    let surface = pointing.surface;
    let delta = Point::new(Dp::new(0.0), Dp::new(30.0));
    let scrolled = || DeviceEvent::Axis {
        pointer: MOUSE,
        at: at(),
        delta,
    };
    assert_eq!(
        pointing.translator.scroll(surface, at(), delta),
        [
            DeviceEvent::PointerEnter {
                pointer: MOUSE,
                surface,
                at: at()
            },
            scrolled(),
        ]
    );
    assert_eq!(
        pointing.translator.scroll(surface, at(), delta),
        [scrolled()]
    );
    Ok(())
}

#[test]
fn coalesced_touch_samples_arrive_as_earlier_frames_before_the_latest_position() -> TestResult {
    let mut pointing = Pointing::new()?;
    let surface = pointing.surface;
    drop(pointing.send(PointerType::Touch, PointerPhase::Down, 0, 5)?);
    let move_input = PointerInput {
        id: 5,
        device: PointerType::Touch,
        phase: PointerPhase::Move,
        buttons: 0,
        x: 30.0,
        y: 40.0,
        time: DomTimestamp(16.0),
    };
    let earlier = [
        PointerSample {
            x: 15.0,
            y: 25.0,
            time: DomTimestamp(8.0),
        },
        PointerSample {
            x: f64::NAN,
            y: 25.0,
            time: DomTimestamp(10.0),
        },
        PointerSample {
            x: 22.0,
            y: 32.0,
            time: DomTimestamp(12.0),
        },
    ];
    let outcome =
        pointing
            .translator
            .translate(&move_input, &earlier, surface, &mut pointing.serials)?;
    assert_eq!(
        outcome.events,
        [DeviceEvent::TouchMotion(vec![TouchMotion {
            touches: vec![MovingTouch {
                id: TouchId { seat: 0, point: 5 },
                kind: PointerKind::Finger,
            }],
            earlier: vec![
                TouchFrame {
                    time: input_time_at_millis(8),
                    positions: vec![Point::new(Dp::new(15.0), Dp::new(25.0))],
                },
                TouchFrame {
                    time: input_time_at_millis(12),
                    positions: vec![Point::new(Dp::new(22.0), Dp::new(32.0))],
                },
            ],
            latest: TouchFrame {
                time: input_time_at_millis(16),
                positions: vec![Point::new(Dp::new(30.0), Dp::new(40.0))],
            },
        }])]
    );
    Ok(())
}
