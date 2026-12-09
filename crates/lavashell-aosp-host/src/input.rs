// SPDX-License-Identifier: GPL-3.0-only
use crate::host::AospReports;
use crate::native_api::NativeApi;
use crate::scroll_factors::ScrollFactors;
use lavashell_core::geometry::{Point, Rect, ScaledViewport};
use lavashell_core::surface::SurfaceId;
use lavashell_core::ui::{PointerButton, PointerKind, TouchId};
use lavashell_core::units::{Finite, Positive, Px};
use lavashell_core::view::{InputTime, TouchSample};
use lavashell_platform::{
    DeviceEvent, InputSerial, KeyboardDevice, MovingTouch, OutputId, PointerDevice, PressState,
    TouchFrame, TouchMotion,
};

mod serials;
mod touch_seats;

pub(crate) use serials::InputSerials;
pub(crate) use touch_seats::TouchSeats;

pub(crate) fn mouse_on(output: OutputId) -> PointerDevice {
    PointerDevice(output.0)
}

pub(crate) fn keyboard_on(output: OutputId) -> KeyboardDevice {
    KeyboardDevice(output.0)
}

pub(crate) fn screen_of_mouse(mouse: PointerDevice) -> OutputId {
    OutputId(mouse.0)
}

#[derive(Clone, Debug, PartialEq)]
pub struct MotionEvent(pub(crate) Motion);

impl MotionEvent {
    #[must_use]
    pub fn touch(seat: i64, action: TouchAction) -> Self {
        Self(Motion::Touch { seat, action })
    }
}

#[must_use]
pub fn mouse_motion(action: MouseAction) -> MotionEvent {
    MotionEvent(Motion::Mouse(action))
}

#[derive(Clone, Debug, PartialEq)]
pub(crate) enum Motion {
    Touch { seat: i64, action: TouchAction },
    Mouse(MouseAction),
}

#[derive(Clone, Debug, PartialEq)]
pub enum TouchAction {
    Down {
        time: InputTime,
        pointer: TouchPointer,
    },
    Up {
        time: InputTime,
        pointer: TouchPointer,
    },
    Move {
        history: Vec<HistoricalPositions>,
        current: TouchPositions,
    },
    Cancel(Vec<i32>),
}

#[derive(Clone, Debug, PartialEq)]
pub struct TouchPositions {
    pub time: InputTime,
    pub pointers: Vec<TouchPointer>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct HistoricalPositions {
    pub time: InputTime,
    pub positions: Vec<PixelPosition>,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PixelPosition {
    pub x: Px,
    pub y: Px,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TouchPointer {
    pub id: i32,
    pub kind: PointerKind,
    pub x: Px,
    pub y: Px,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum MouseAction {
    Move(MousePosition),
    Button {
        position: MousePosition,
        button: PointerButton,
        state: PressState,
        time: InputTime,
    },
    Scroll {
        position: MousePosition,
        right: Finite,
        up: Finite,
    },
    Exit,
    Cancel,
}

impl MouseAction {
    fn holds(&self) -> bool {
        match self {
            Self::Move(position)
            | Self::Button { position, .. }
            | Self::Scroll { position, .. } => position.held,
            Self::Exit | Self::Cancel => false,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct MousePosition {
    pub x: Px,
    pub y: Px,
    pub held: bool,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct ShownSurface {
    pub(crate) id: SurfaceId,
    pub(crate) scaled_viewport: ScaledViewport,
}

impl ShownSurface {
    pub(crate) fn point(self, x: Px, y: Px) -> Point {
        let ScaledViewport { viewport, scale } = self.scaled_viewport;
        scale.point(viewport, x, y)
    }

    fn wheel_delta(self, factors: ScrollFactors, right: Finite, up: Finite) -> Option<Point> {
        let pixels =
            |ticks: Finite, factor: Positive| Px::new((ticks * Finite::from(factor)).get());
        let delta = self.point(
            pixels(right, factors.horizontal_pixels),
            pixels(-up, factors.vertical_pixels),
        );
        let moves = delta != Point::default();
        (moves && delta.x.is_finite() && delta.y.is_finite()).then_some(delta)
    }

    fn contains_mouse_at(self, position: MousePosition) -> bool {
        let area = Rect::from_size(self.scaled_viewport.viewport.size);
        position.held || area.contains(self.point(position.x, position.y))
    }
}

pub(crate) struct MotionTranslator {
    mouse: PointerDevice,
    entered: Option<SurfaceId>,
    held: bool,
}

impl MotionTranslator {
    pub(crate) fn new(output: OutputId) -> Self {
        Self {
            mouse: mouse_on(output),
            entered: None,
            held: false,
        }
    }

    pub(crate) fn holds(&self, pointer: PointerDevice) -> bool {
        pointer == self.mouse && self.held
    }

    pub(crate) fn report<P: NativeApi>(
        &mut self,
        event: MotionEvent,
        serial: InputSerial,
        shown: Option<ShownSurface>,
        scroll_factors: Option<ScrollFactors>,
        reports: &AospReports<P>,
    ) {
        for device_event in self.translate(event, serial, shown, scroll_factors) {
            reports.report(device_event);
        }
    }

    pub(crate) fn translate(
        &mut self,
        MotionEvent(motion): MotionEvent,
        serial: InputSerial,
        shown: Option<ShownSurface>,
        scroll_factors: Option<ScrollFactors>,
    ) -> Vec<DeviceEvent> {
        if let Motion::Mouse(action) = &motion {
            self.held = action.holds();
        }
        let Some(shown) = shown else {
            return Vec::new();
        };
        match motion {
            Motion::Touch { seat, action } => touch_events(seat, action, shown),
            Motion::Mouse(action) => self.mouse_events(action, serial, shown, scroll_factors),
        }
    }

    fn mouse_events(
        &mut self,
        action: MouseAction,
        serial: InputSerial,
        shown: ShownSurface,
        scroll_factors: Option<ScrollFactors>,
    ) -> Vec<DeviceEvent> {
        match action {
            MouseAction::Move(position) if shown.contains_mouse_at(position) => {
                let at = shown.point(position.x, position.y);
                let motion = DeviceEvent::PointerMotion {
                    pointer: self.mouse,
                    at,
                };
                vec![self.enter(at, shown).unwrap_or(motion)]
            }
            MouseAction::Button {
                position,
                button,
                state,
                time,
            } => {
                let at = shown.point(position.x, position.y);
                let press = DeviceEvent::Button {
                    pointer: self.mouse,
                    button,
                    state,
                    at,
                    time,
                    serial,
                };
                let entered = self.enter(at, shown);
                let left = if shown.contains_mouse_at(position) {
                    None
                } else {
                    self.leave()
                };
                entered.into_iter().chain([press]).chain(left).collect()
            }
            MouseAction::Scroll {
                position,
                right,
                up,
            } if shown.contains_mouse_at(position) => {
                let delta =
                    scroll_factors.and_then(|factors| shown.wheel_delta(factors, right, up));
                let Some(delta) = delta else {
                    return Vec::new();
                };
                let at = shown.point(position.x, position.y);
                let scroll = DeviceEvent::Axis {
                    pointer: self.mouse,
                    at,
                    delta,
                };
                self.enter(at, shown).into_iter().chain([scroll]).collect()
            }
            MouseAction::Move(_)
            | MouseAction::Scroll { .. }
            | MouseAction::Exit
            | MouseAction::Cancel => self.leave().into_iter().collect(),
        }
    }

    fn enter(&mut self, at: Point, shown: ShownSurface) -> Option<DeviceEvent> {
        let entered = self.entered.replace(shown.id);
        (entered != Some(shown.id)).then_some(DeviceEvent::PointerEnter {
            pointer: self.mouse,
            surface: shown.id,
            at,
        })
    }

    fn leave(&mut self) -> Option<DeviceEvent> {
        let entered = self.entered.take();
        entered.map(|_| DeviceEvent::PointerLeave {
            pointer: self.mouse,
        })
    }
}

fn touch_events(seat: i64, action: TouchAction, shown: ShownSurface) -> Vec<DeviceEvent> {
    let id = |point| TouchId { seat, point };
    let sample = |pointer: TouchPointer, time| TouchSample {
        id: id(pointer.id),
        at: shown.point(pointer.x, pointer.y),
        kind: pointer.kind,
        time,
    };
    match action {
        TouchAction::Down { time, pointer } => vec![DeviceEvent::TouchDown {
            surface: shown.id,
            sample: sample(pointer, time),
        }],
        TouchAction::Up { time, pointer } => vec![DeviceEvent::TouchUp(sample(pointer, time))],
        TouchAction::Move { history, current } => {
            vec![DeviceEvent::TouchMotion(vec![touch_motion(
                seat, history, current, shown,
            )])]
        }
        TouchAction::Cancel(points) => (points.into_iter())
            .map(|point| DeviceEvent::TouchCancel(id(point)))
            .collect(),
    }
}

fn touch_motion(
    seat: i64,
    history: Vec<HistoricalPositions>,
    current: TouchPositions,
    shown: ShownSurface,
) -> TouchMotion {
    let touches = (current.pointers.iter())
        .map(|pointer| MovingTouch {
            id: TouchId {
                seat,
                point: pointer.id,
            },
            kind: pointer.kind,
        })
        .collect();
    let earlier = (history.into_iter())
        .map(|moment| TouchFrame {
            time: moment.time,
            positions: (moment.positions.into_iter())
                .map(|position| shown.point(position.x, position.y))
                .collect(),
        })
        .collect();
    let latest = TouchFrame {
        time: current.time,
        positions: (current.pointers.into_iter())
            .map(|pointer| shown.point(pointer.x, pointer.y))
            .collect(),
    };
    TouchMotion {
        touches,
        earlier,
        latest,
    }
}
