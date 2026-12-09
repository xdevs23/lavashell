// SPDX-License-Identifier: GPL-3.0-only
use crate::display::css_point;
use crate::timing::DomTimestamp;
use lavashell_core::geometry::Point;
use lavashell_core::surface::SurfaceId;
use lavashell_core::ui::{PointerButton, PointerKind, TouchId};
use lavashell_core::view::{InputTime, TouchSample};
use lavashell_ids::IdsExhausted;
use lavashell_platform::{
    DeviceEvent, InputSerials, MovingTouch, PointerDevice, PressState, TouchFrame, TouchMotion,
};
use std::collections::BTreeMap;
use std::str::FromStr;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PointerSample {
    pub x: f64,
    pub y: f64,
    pub time: DomTimestamp,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PointerInput {
    pub id: i32,
    pub device: PointerType,
    pub phase: PointerPhase,
    pub buttons: u16,
    pub x: f64,
    pub y: f64,
    pub time: DomTimestamp,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PointerType {
    Mouse,
    Pen,
    Touch,
}

#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
#[error("the pointer type {0:?} is not a known device")]
pub struct UnknownPointerType(pub String);

// https://www.w3.org/TR/2026/REC-pointerevents3-20260630/#dom-pointerevent-pointertype
impl FromStr for PointerType {
    type Err = UnknownPointerType;

    fn from_str(name: &str) -> Result<Self, UnknownPointerType> {
        match name {
            "mouse" => Ok(Self::Mouse),
            "pen" => Ok(Self::Pen),
            "touch" => Ok(Self::Touch),
            unknown => Err(UnknownPointerType(unknown.to_owned())),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PointerPhase {
    Enter,
    Down,
    Move,
    Up,
    Cancel,
    Leave,
}

#[derive(Debug, Default, PartialEq)]
pub(crate) struct PointerOutcome {
    pub(crate) events: Vec<DeviceEvent>,
    pub(crate) capture: Option<i32>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct HeldButtons(u16);

// https://www.w3.org/TR/2026/REC-pointerevents3-20260630/#the-buttons-property
impl HeldButtons {
    const NONE: Self = Self(0);
    const PEN_CONTACT: Self = Self(1 | 32);

    fn bits_of(button: PointerButton) -> u16 {
        match button {
            PointerButton::Primary => 1,
            PointerButton::Secondary => 2,
            PointerButton::Tertiary => 4,
            PointerButton::Other => !(1 | 2 | 4),
        }
    }

    fn holds(self, button: PointerButton) -> bool {
        self.0 & Self::bits_of(button) != 0
    }

    fn changes_to(self, later: Self) -> impl Iterator<Item = (PointerButton, PressState)> {
        (PointerButton::ALL.into_iter())
            .filter(move |button| self.holds(*button) != later.holds(*button))
            .map(move |button| {
                let state = if later.holds(button) {
                    PressState::Pressed
                } else {
                    PressState::Released
                };
                (button, state)
            })
    }

    fn touches_with_pen(self) -> bool {
        self.0 & Self::PEN_CONTACT.0 != 0
    }
}

#[derive(Debug)]
pub(crate) struct PointerTranslator {
    mouse: PointerDevice,
    entered: Option<SurfaceId>,
    held: HeldButtons,
    touches: BTreeMap<i32, PointerKind>,
}

impl PointerTranslator {
    pub(crate) fn new(mouse: PointerDevice) -> Self {
        Self {
            mouse,
            entered: None,
            held: HeldButtons::NONE,
            touches: BTreeMap::new(),
        }
    }

    pub(crate) fn mouse(&self) -> PointerDevice {
        self.mouse
    }

    pub(crate) fn translate(
        &mut self,
        input: &PointerInput,
        earlier: &[PointerSample],
        surface: SurfaceId,
        serials: &mut InputSerials,
    ) -> Result<PointerOutcome, IdsExhausted> {
        let (Some(at), Some(time)) = (css_point(input.x, input.y), input.time.input_time()) else {
            return Ok(PointerOutcome::default());
        };
        let moment = Moment { at, time };
        match input.device {
            PointerType::Mouse => self.mouse_events(input, moment, surface, serials),
            PointerType::Pen => {
                Ok(self.touch_events(input, moment, earlier, surface, PointerKind::Pen))
            }
            PointerType::Touch => {
                Ok(self.touch_events(input, moment, earlier, surface, PointerKind::Finger))
            }
        }
    }

    pub(crate) fn scroll(
        &mut self,
        surface: SurfaceId,
        at: Point,
        delta: Point,
    ) -> Vec<DeviceEvent> {
        let scrolled = DeviceEvent::Axis {
            pointer: self.mouse,
            at,
            delta,
        };
        self.enter(surface, at)
            .into_iter()
            .chain([scrolled])
            .collect()
    }

    pub(crate) fn forget_surface(&mut self) -> Vec<DeviceEvent> {
        self.held = HeldButtons::NONE;
        let cancelled = std::mem::take(&mut self.touches)
            .into_keys()
            .map(|point| DeviceEvent::TouchCancel(touch_id(point)));
        self.leave().into_iter().chain(cancelled).collect()
    }

    fn mouse_events(
        &mut self,
        input: &PointerInput,
        Moment { at, time }: Moment,
        surface: SurfaceId,
        serials: &mut InputSerials,
    ) -> Result<PointerOutcome, IdsExhausted> {
        if let PointerPhase::Leave | PointerPhase::Cancel = input.phase {
            if input.phase == PointerPhase::Cancel {
                self.held = HeldButtons::NONE;
            }
            return Ok(PointerOutcome {
                events: self.leave().into_iter().collect(),
                capture: None,
            });
        }
        let held = HeldButtons(input.buttons);
        let entered = self.enter(surface, at);
        let mut events: Vec<DeviceEvent> = entered.into_iter().collect();
        let changes: Vec<_> = self.held.changes_to(held).collect();
        if events.is_empty() && changes.is_empty() {
            events.push(DeviceEvent::PointerMotion {
                pointer: self.mouse,
                at,
            });
        }
        for (button, state) in changes {
            events.push(DeviceEvent::Button {
                pointer: self.mouse,
                button,
                state,
                at,
                time,
                serial: serials.issue()?,
            });
        }
        let capture =
            (self.held == HeldButtons::NONE && held != HeldButtons::NONE).then_some(input.id);
        self.held = held;
        Ok(PointerOutcome { events, capture })
    }

    fn touch_events(
        &mut self,
        input: &PointerInput,
        moment: Moment,
        earlier: &[PointerSample],
        surface: SurfaceId,
        kind: PointerKind,
    ) -> PointerOutcome {
        let point = input.id;
        let sample = moment.sample(point, kind);
        let event = match input.phase {
            PointerPhase::Down if Self::starts_contact(input) => (self.touches)
                .insert(point, kind)
                .is_none()
                .then_some(DeviceEvent::TouchDown { surface, sample }),
            PointerPhase::Move => self.touches.contains_key(&point).then(|| {
                let earlier = (earlier.iter())
                    .filter_map(|sample| {
                        Some(TouchFrame {
                            time: sample.time.input_time()?,
                            positions: vec![css_point(sample.x, sample.y)?],
                        })
                    })
                    .collect();
                DeviceEvent::TouchMotion(vec![TouchMotion {
                    touches: vec![MovingTouch {
                        id: touch_id(point),
                        kind,
                    }],
                    earlier,
                    latest: TouchFrame {
                        time: moment.time,
                        positions: vec![moment.at],
                    },
                }])
            }),
            PointerPhase::Up => (self.touches.remove(&point)).map(|_| DeviceEvent::TouchUp(sample)),
            PointerPhase::Cancel => {
                (self.touches.remove(&point)).map(|_| DeviceEvent::TouchCancel(touch_id(point)))
            }
            PointerPhase::Enter | PointerPhase::Down | PointerPhase::Leave => None,
        };
        PointerOutcome {
            events: event.into_iter().collect(),
            capture: None,
        }
    }

    fn starts_contact(input: &PointerInput) -> bool {
        match input.device {
            PointerType::Pen => HeldButtons(input.buttons).touches_with_pen(),
            PointerType::Touch => true,
            PointerType::Mouse => false,
        }
    }

    fn enter(&mut self, surface: SurfaceId, at: Point) -> Option<DeviceEvent> {
        let entered = self.entered.replace(surface);
        (entered != Some(surface)).then_some(DeviceEvent::PointerEnter {
            pointer: self.mouse,
            surface,
            at,
        })
    }

    fn leave(&mut self) -> Option<DeviceEvent> {
        self.entered.take().map(|_| DeviceEvent::PointerLeave {
            pointer: self.mouse,
        })
    }
}

#[derive(Clone, Copy)]
struct Moment {
    at: Point,
    time: InputTime,
}

impl Moment {
    fn sample(self, point: i32, kind: PointerKind) -> TouchSample {
        TouchSample {
            id: touch_id(point),
            at: self.at,
            kind,
            time: self.time,
        }
    }
}

fn touch_id(point: i32) -> TouchId {
    TouchId { seat: 0, point }
}

#[cfg(test)]
mod tests;
