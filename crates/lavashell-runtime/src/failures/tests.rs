// SPDX-License-Identifier: GPL-3.0-only
use crate::observers::Observers;
use crate::test_error::TestResult;
use crate::test_log::recorded;
use lavashell_core::prelude::*;
use lavashell_core::surface::SurfaceId;
use lavashell_core::view::frame_into;
use lavashell_core::view::{ComponentFailure, Failures};
use lavashell_test_fixtures::{FrameFailure, NoText, issued_surface_id};
use std::cell::RefCell;
use std::rc::Rc;

fn failed_frame() -> TestResult<Failures> {
    let mut view = View::new(lavashell_test_fixtures::facts(), |ui| {
        ui.scoped("forecast", Modifier::new().tag("forecast"), |ui| {
            ui.fail(NumberError::OutOfRange);
        });
        ui.scoped("radar", Modifier::new().tag("radar"), |ui| {
            ui.fail(NumberError::NotFinite);
        });
    });
    let viewport = Viewport::new(Size::new(10.dp(), 10.dp()), Density::ONE);
    let mut scene = SceneBuilder::default();
    let frame = frame_into(&mut view, viewport, &mut NoText, &mut scene);
    Ok(frame.map_err(FrameFailure::Frame)?)
}

fn logged_failures() -> [(log::Level, String); 2] {
    [
        "component \"forecast\" failed: a component composes a number that is not valid: \
         the number is outside the range of its type",
        "component \"radar\" failed: a component composes a number that is not valid: \
         the number must be finite",
    ]
    .map(|message| (log::Level::Error, message.to_owned()))
}

#[test]
fn each_failed_component_is_logged_as_an_error_with_its_causes() -> TestResult {
    let failures = failed_frame()?;
    let surface = issued_surface_id(7)?;
    let mut observers = Observers::default();
    let ((), logged) = recorded(|| observers.report_failures(surface, failures))?;
    assert_eq!(logged, logged_failures());
    Ok(())
}

#[test]
fn a_failure_observer_receives_each_failed_component_that_is_also_logged() -> TestResult {
    let failures = failed_frame()?;
    let surface = issued_surface_id(7)?;
    let expected: Vec<_> = (failures.clone().into_iter())
        .map(|failure| (surface, failure))
        .collect();
    let received = Rc::new(RefCell::new(Vec::new()));
    let observed = Rc::clone(&received);
    let mut observers = Observers {
        failure: Some(Box::new(
            move |surface: SurfaceId, failure: ComponentFailure| {
                observed.borrow_mut().push((surface, failure));
            },
        )),
        ..Observers::default()
    };
    let ((), logged) = recorded(|| observers.report_failures(surface, failures))?;
    assert_eq!(logged, logged_failures());
    assert_eq!(received.take(), expected);
    Ok(())
}
