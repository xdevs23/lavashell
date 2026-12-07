// SPDX-License-Identifier: GPL-3.0-only
use super::shielded::{Shield, Shielded};
use super::*;

fn dragging_child() -> Result<Shielded, TestError> {
    Shielded::composed(|ui, heard| {
        let dragged = heard.clone();
        let child = Modifier::new()
            .tag("child")
            .on_drag(Axis::Horizontal, move |input| {
                dragged.update(|heard| heard.push(Heard::Dragged("child", input.phase)));
            });
        ui.spacer(100.dp(), 40.dp(), child);
    })
}

#[derive(Clone, Copy)]
enum Device {
    Mouse,
    Finger,
}

impl Device {
    fn down(self, at: Point) -> InputEvent {
        match self {
            Self::Mouse => InputEvent::Press(at),
            Self::Finger => InputEvent::TouchDown(finger(1, at)),
        }
    }

    fn moved(self, at: Point) -> InputEvent {
        match self {
            Self::Mouse => InputEvent::Move(at),
            Self::Finger => InputEvent::TouchMove(finger(1, at)),
        }
    }

    fn up(self, at: Point) -> InputEvent {
        match self {
            Self::Mouse => InputEvent::Release(at),
            Self::Finger => InputEvent::TouchUp(finger(1, at)),
        }
    }
}

fn drag_shielded_midway(device: Device, shield: Shield) -> Result<Vec<Heard>, TestError> {
    let mut shielded = dragging_child()?;
    let start = shielded.view.tagged_center(&"child")?;
    let step = |steps: i32| start.offset(Dp::new(f64::from(steps) * 20.0), Dp::ZERO);
    let started = shielded.input([device.down(start), device.moved(step(1))])?;
    assert_eq!(
        started.first(),
        Some(&Heard::Dragged("child", DragPhase::Started))
    );
    shielded.shield.set(shield);
    shielded.frame()?;
    let after_shielding = shielded.heard.get();
    shielded.heard.set(Vec::new());
    let after_moving_on = shielded.input([device.moved(step(2)), device.up(step(2))])?;
    Ok([after_shielding, after_moving_on].concat())
}

#[test]
fn shielding_the_pointer_or_touch_midway_cancels_the_drag_of_the_child() -> TestResult {
    let cancelled = [Heard::Dragged("child", DragPhase::Cancelled)];
    for (device, shield) in [
        (Device::Mouse, Shield::Stopped),
        (Device::Mouse, Shield::Blocking(InputKind::Pointer)),
        (Device::Finger, Shield::Stopped),
        (Device::Finger, Shield::Blocking(InputKind::Touch)),
    ] {
        assert_eq!(
            drag_shielded_midway(device, shield)?,
            cancelled,
            "{shield:?}"
        );
    }
    Ok(())
}

#[test]
fn blocking_another_input_kind_midway_lets_the_drag_of_the_child_finish() -> TestResult {
    let finished = [
        Heard::Dragged("child", DragPhase::Moved),
        Heard::Dragged("child", DragPhase::Ended),
    ];
    for (device, shield) in [
        (Device::Mouse, Shield::Blocking(InputKind::Touch)),
        (Device::Finger, Shield::Blocking(InputKind::Pointer)),
        (Device::Mouse, Shield::Blocking(InputKind::Key)),
    ] {
        assert_eq!(
            drag_shielded_midway(device, shield)?,
            finished,
            "{shield:?}"
        );
    }
    Ok(())
}
