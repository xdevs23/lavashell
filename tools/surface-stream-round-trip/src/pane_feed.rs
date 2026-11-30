// SPDX-License-Identifier: GPL-3.0-only
use crate::pane_delivery::PaneDelivery;
use lavashell_actor::{Closed, Merge, Receiver};
use lavashell_core::prelude::*;
use lavashell_renderer::DrawFailures;
use lavashell_runtime::frame_report::FrameReport;
use lavashell_runtime::window::Window;
use lavashell_runtime::{App, SetupError};
use lavashell_test_fixtures::facts;
use std::cell::{Cell, RefCell};
use std::rc::Rc;

struct PanesArrived;

pub fn app_fed_by<T: Merge + 'static>(
    requested: Receiver<T>,
    shown: State<T>,
    window: Window,
    delivered: impl Fn(DrawFailures) + 'static,
    compose: impl FnMut(&mut Ui) + 'static,
) -> Result<App, SetupError> {
    let latest = Rc::new(Cell::new(None));
    let arriving = Rc::clone(&latest);
    let closed = Rc::new(Cell::new(false));
    let closing = Rc::clone(&closed);
    let delivery = Rc::new(RefCell::new(PaneDelivery::default()));
    let setting = Rc::clone(&delivery);
    let requested = Rc::new(requested);
    let intake = Rc::clone(&requested);
    let mut app = App::new()
        .facts(facts())
        .on_frame(move |frame| {
            if let Some(pane) = latest.take() {
                shown.set(pane);
                setting.borrow_mut().record_set_in(frame);
            }
        })
        .frame_observer(move |report: FrameReport| {
            let Some(submission) = report.submission else {
                return;
            };
            let taken = (delivery.borrow_mut())
                .take_draws_left_out_of_delivery(report.timing, submission.draw_failures);
            if let Some(left_out) = taken {
                delivered(left_out);
            }
        })
        .exit_when(move || closed.get());
    let doorbell = app.on_message(move |PanesArrived| match intake.take_arrived() {
        Ok(panes) => {
            if let Some(pane) = panes.into_iter().last() {
                arriving.set(Some(pane));
            }
        }
        Err(Closed) => closing.set(true),
    });
    requested.on_arrival(move || {
        let _ended_run_takes_no_panes = doorbell.send(PanesArrived);
    });
    app.window(window, compose)?;
    Ok(app)
}

#[cfg(all(test, not(target_os = "android")))]
mod tests;
