// SPDX-License-Identifier: GPL-3.0-only
use super::*;
use crate::test_error::TestError;
use crate::test_watch::{serve, text};
use crate::{mouse, title_bar_actions};
use lavashell_actor::mailbox;
use lavashell_core::local::{HostLocal, LocalReport};
use lavashell_core::platform::DOUBLE_PRESS;
use lavashell_core::window::{DragRegionPress, WindowControl};
use lavashell_desktop::DesktopServices;
use lavashell_platform::PlatformEvent;
use lavashell_test_fixtures::{FrameFailure, ReportReading, Reported, read_report, test_bus};
use std::collections::HashMap;
use std::fmt;
use std::time::Duration;
use zbus::zvariant::OwnedValue;

const REPORTED_LOCALS: usize = 4;

fn local_report(event: PlatformEvent) -> Result<LocalReport, TestError> {
    match event {
        PlatformEvent::Local(report) => Ok(report),
        _ => Err(TestError::NotALocalReport),
    }
}

fn reports_of<T: Clone + PartialEq + fmt::Debug + Send + 'static>(
    reports: &[LocalReport],
    local: &'static HostLocal<T>,
) -> Result<Vec<ReportReading<T>>, FrameFailure> {
    let readings = (reports.iter())
        .map(|report| read_report(report, local))
        .collect::<Result<Vec<_>, _>>()?;
    Ok((readings.into_iter())
        .filter(|reading| *reading != Reported::OtherLocal)
        .collect())
}

#[test]
fn register_adds_the_mouse_and_title_bar_sources_that_report_the_portal_settings_to_the_view()
-> Result<(), TestError> {
    test_bus::run(&["DBUS_SESSION_BUS_ADDRESS"], || {
        let _portal_served_for_the_test = serve(HashMap::from([
            (
                mouse::NAMESPACE.to_owned(),
                HashMap::from([("double-click".to_owned(), OwnedValue::from(400))]),
            ),
            (
                title_bar_actions::NAMESPACE.to_owned(),
                HashMap::from([("action-double-click-titlebar".to_owned(), text("minimize"))]),
            ),
        ]))?;
        let mut store = Store::default();
        lavashell_desktop_settings::register::register(&mut store);
        register(&mut store);
        let (sender, view) = mailbox::<PlatformEvent>();
        let outlet = sender.outlet(|event| event);
        drop(sender);
        let reports = DesktopServices::set_up(&store).watch_while(outlet, || {
            let mut reports = Vec::new();
            while reports.len() < REPORTED_LOCALS {
                for event in view.take()? {
                    reports.push(local_report(event)?);
                }
            }
            Ok::<_, TestError>(reports)
        })??;
        assert_eq!(
            reports_of(&reports, &DOUBLE_PRESS)?,
            [Reported::Value(Duration::from_millis(400))]
        );
        assert_eq!(
            reports_of(&reports, DragRegionPress::DoublePress.control())?,
            [Reported::Value(Some(WindowControl::Minimize))]
        );
        Ok(())
    })
}
