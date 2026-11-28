// SPDX-License-Identifier: GPL-3.0-only
pub mod stage;

use crate::{Error, Recording, RenderCpuTimes, Steps, write_capture};
use lavashell::core::view::press_and_release_at;
use lavashell::keyboard::{Placement, Side};
use lavashell::prelude::*;
use lavashell_example_support::{ThemeChoice, default_app};
use lavashell_on_screen_keyboard::{
    CopyKey, app, copy,
    model::{Demo, docked},
    scene::{self, FIELD},
};
use lavashell_test_platform::{HostScript, RecordedFrame};
use stage::{QUERY, finger, press_field_end, press_key};
use std::{cell::RefCell, collections::BTreeMap, rc::Rc, time::Duration};

#[derive(Clone, Copy)]
enum Take {
    Sequence(&'static str),
    Still(&'static str),
    Unrecorded,
}

pub fn record(recording: &Recording, theme: ThemeChoice) -> Result<RenderCpuTimes, Error> {
    let demo = Demo::new(theme)?;
    let steps = steps(&demo);
    let script = HostScript::new(scene::density()).record_until_rest(recording.interval);
    let app = app(default_app()?, &demo, scene::screen(), false)?;
    let (frames, render_cpu_times) = steps.record(app, script)?;
    write(recording, frames)?;
    Ok(render_cpu_times)
}

fn steps(demo: &Demo) -> Steps<Demo, Take, Error> {
    let pixel = Viewport::new(scene::screen(), scene::density()).pixel();
    let mut steps = Steps::new(demo.clone());
    steps.push_at_rest_and_mark(Take::Sequence("show"), move |view, _, _| {
        press_field_end(view, pixel)
    });
    steps.push_at_rest_and_mark(Take::Unrecorded, |view, _, typed| {
        (QUERY.chars())
            .try_for_each(|character| press_key(view, &stage::key_name(typed, character)))
    });
    steps.push_at_rest_and_mark(Take::Sequence("hide"), |view, _, shown| {
        let outside = outside_field(view, shown)?;
        press_and_release_at(view, outside);
        Ok(())
    });
    steps.push_at_rest_and_mark(Take::Unrecorded, move |view, _, _| {
        press_field_end(view, pixel)
    });
    previews(&mut steps);
    for placement in [docked(Side::Left), Placement::FullWidth] {
        steps.push_at_rest_and_mark(Take::Sequence("dock"), move |_, _, placed| {
            placed.placement.set(placement);
            Ok(())
        });
    }
    steps.push_at_rest_and_mark(Take::Unrecorded, |view, _, _| {
        press_key(view, copy(CopyKey::Back))
    });
    steps.push_at_rest_and_mark(Take::Still("reduced-motion-before"), |view, _, _| {
        view.provide(&MOTION, MotionPreference::Reduced);
        Ok(())
    });
    steps.push_at_rest_and_mark(Take::Still("reduced-motion-after"), move |view, _, _| {
        press_field_end(view, pixel)
    });
    steps
}

fn previews(steps: &mut Steps<Demo, Take, Error>) {
    let fingers = Fingers::default();
    let (preview, previews) = (Take::Sequence("preview"), Take::Sequence("previews"));
    let gestures = [
        (preview, 0, vec![Finger::Down(1, "y")]),
        (preview, 100, vec![Finger::Up(1)]),
        (previews, 200, vec![Finger::Down(1, "y")]),
        (previews, 300, vec![Finger::Up(1), Finger::Down(2, "u")]),
        (previews, 400, vec![Finger::Up(2)]),
    ];
    for (take, millis, moves) in gestures {
        let fingers = fingers.clone();
        let time = InputTime(Duration::from_millis(millis));
        steps.push_at_rest_and_mark(take, move |view, _, _| {
            moves
                .into_iter()
                .try_for_each(|change| fingers.apply(view, change, time))
        });
    }
}

#[derive(Clone, Copy)]
enum Finger {
    Down(i32, &'static str),
    Up(i32),
}

#[derive(Clone, Default)]
struct Fingers(Rc<RefCell<BTreeMap<i32, Point>>>);

impl Fingers {
    fn apply(&self, view: &mut View, change: Finger, time: InputTime) -> Result<(), Error> {
        match change {
            Finger::Down(point, key) => {
                let at = stage::key(view, key)?;
                let _not_down_before = self.0.borrow_mut().insert(point, at);
                view.input(InputEvent::TouchDown(finger(time, point, at)));
            }
            Finger::Up(point) => {
                if let Some(at) = self.0.borrow_mut().remove(&point) {
                    view.input(InputEvent::TouchUp(finger(time, point, at)));
                }
            }
        }
        Ok(())
    }
}

fn outside_field(view: &View, demo: &Demo) -> Result<Point, Error> {
    let field = (view.bounds_of(&FIELD)).ok_or(Error::MissingField)?;
    let panel = stage::panel(view, demo)?.bounds;
    let below_field = field.y + field.height;
    let width = scene::screen().width;
    Ok(Rect::new(Dp::ZERO, below_field, width, panel.y - below_field).center())
}

fn write(recording: &Recording, frames: Vec<(Take, RecordedFrame)>) -> Result<(), Error> {
    let mut numbered = BTreeMap::<&str, usize>::new();
    let mut stills = BTreeMap::new();
    for (take, frame) in frames {
        match take {
            Take::Sequence(name) => {
                let index = numbered.entry(name).or_default();
                let path = recording
                    .directory
                    .join(name)
                    .join(format!("{index:03}.png"));
                write_capture(path, &frame.png)?;
                *index += 1;
            }
            Take::Still(name) => {
                let _earlier_frame = stills.insert(name, frame.png);
            }
            Take::Unrecorded => {}
        }
    }
    for (name, png) in stills {
        write_capture(recording.directory.join(format!("{name}.png")), &png)?;
    }
    Ok(())
}
