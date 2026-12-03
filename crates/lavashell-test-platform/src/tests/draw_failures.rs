// SPDX-License-Identifier: GPL-3.0-only
use super::{SIXTY_HERTZ, TestResult, app};
use crate::{HostBackend, HostScript, ScriptedSetup, TestPlatform};
use lavashell_core::gradient::{Gradient, GradientKind};
use lavashell_core::prelude::{Density, DpExt, Modifier, Point, Rect, Size};
use lavashell_renderer::{DrawFailure, DrawFailures};
use lavashell_runtime::run;
use std::cell::RefCell;
use std::rc::Rc;

#[test]
fn a_frame_report_counts_the_draws_the_renderer_left_out_of_the_frame() -> TestResult {
    let stopless = Gradient::new(
        GradientKind::Linear {
            from: Point::new(0.dp(), 0.dp()),
            to: Point::new(8.dp(), 0.dp()),
        },
        Vec::new(),
    );
    let square = Rect::new(0.dp(), 0.dp(), 10.dp(), 10.dp());
    let reported = Rc::new(RefCell::new(Vec::<DrawFailures>::new()));
    let observed = Rc::clone(&reported);
    let app = app(move |ui| {
        let stopless = stopless.clone();
        ui.canvas(Size::new(10.dp(), 10.dp()), Modifier::new(), move |d| {
            d.fill(square, stopless.clone());
        });
    })?
    .frame_observer(move |report| {
        (observed.borrow_mut()).extend(report.submission.map(|shown| shown.draw_failures));
    });
    let script = HostScript::new(Density::ONE).record_until_rest(SIXTY_HERTZ);

    let (ran, frames) = script.serve(|host| {
        run::<TestPlatform<HostBackend>>(app, crate::registered_store(), |registered| {
            ScriptedSetup { host, registered }
        })
    });
    ran?;
    let _frames_recorded_by_the_script = frames?;

    let reported = reported.take();
    let first = reported.first().map(|failures| {
        (
            failures.count(DrawFailure::GradientWithoutStops),
            failures.total(),
        )
    });
    assert_eq!(first, Some((1, 1)));
    Ok(())
}
