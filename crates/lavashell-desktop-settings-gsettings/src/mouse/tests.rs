// SPDX-License-Identifier: GPL-3.0-only
use super::*;
use crate::test_error::TestError;
use crate::test_watch::{WatchedSource, serve, serve_namespace, signal, text};
use futures_lite::future::block_on;
use lavashell_test_fixtures::{FrameFailure, ReportReading, Reported, read_report, test_bus};
use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;
use zbus::zvariant::OwnedValue;

fn reported_double_press(
    value: Option<OwnedValue>,
) -> Result<ReportReading<Duration>, FrameFailure> {
    let value = value.map(SettingValue::from);
    read_report(&MouseKey::DoubleClick.report(value.as_ref()), &DOUBLE_PRESS)
}

fn milliseconds(count: u64) -> Reported<Duration> {
    Reported::Value(Duration::from_millis(count))
}

#[test]
fn a_positive_double_click_time_reports_the_double_press_time_in_milliseconds()
-> Result<(), FrameFailure> {
    for (setting, expected) in [(1, 1), (400, 400), (i32::MAX, 2_147_483_647)] {
        assert_eq!(
            reported_double_press(Some(OwnedValue::from(setting)))?,
            milliseconds(expected)
        );
    }
    Ok(())
}

#[test]
fn a_double_click_time_that_is_not_positive_withdraws_the_double_press_time()
-> Result<(), FrameFailure> {
    for milliseconds in [0, -100, i32::MIN] {
        let value = SettingValue::from(OwnedValue::from(milliseconds));
        assert_eq!(
            double_click_time(&value),
            Err(UnusableDoubleClickTime::NotPositive(milliseconds))
        );
        assert_eq!(
            reported_double_press(Some(OwnedValue::from(milliseconds)))?,
            Reported::Withdrawn
        );
    }
    Ok(())
}

#[test]
fn a_double_click_time_that_is_not_a_32_bit_integer_withdraws_the_double_press_time()
-> Result<(), FrameFailure> {
    for value in [
        OwnedValue::from(400u32),
        OwnedValue::from(400i64),
        OwnedValue::from(400.0),
        text("400"),
    ] {
        let setting = SettingValue::from(value);
        assert_eq!(
            double_click_time(&setting),
            Err(UnusableDoubleClickTime::NotAnInteger)
        );
        assert_eq!(
            read_report(&MouseKey::DoubleClick.report(Some(&setting)), &DOUBLE_PRESS)?,
            Reported::Withdrawn
        );
    }
    Ok(())
}

#[test]
fn a_missing_double_click_time_withdraws_the_double_press_time() -> Result<(), FrameFailure> {
    assert_eq!(reported_double_press(None)?, Reported::Withdrawn);
    Ok(())
}

fn double_presses_until(
    watched: &mut WatchedSource,
    count: usize,
) -> Result<Vec<ReportReading<Duration>>, TestError> {
    Ok((watched.reports_until(count)?.iter())
        .map(|report| read_report(report, &DOUBLE_PRESS))
        .collect::<Result<_, _>>()?)
}

fn watch_mouse_source() -> Result<WatchedSource, TestError> {
    WatchedSource::start(Arc::new(MouseSource))
}

#[test]
fn the_double_click_time_on_the_session_bus_is_reported_as_the_double_press_time()
-> Result<(), TestError> {
    test_bus::run(&["DBUS_SESSION_BUS_ADDRESS"], || {
        let _portal_served_for_the_test = serve_namespace(
            NAMESPACE,
            [
                ("double-click", OwnedValue::from(400)),
                ("speed", OwnedValue::from(0.5)),
            ],
        )?;
        let mut watched = watch_mouse_source()?;
        assert_eq!(double_presses_until(&mut watched, 1)?, [milliseconds(400)]);
        Ok(())
    })
}

#[test]
fn mouse_settings_without_the_double_click_time_withdraw_the_double_press_time()
-> Result<(), TestError> {
    test_bus::run(&["DBUS_SESSION_BUS_ADDRESS"], || {
        let _portal_served_for_the_test =
            serve_namespace(NAMESPACE, [("speed", OwnedValue::from(0.5))])?;
        let mut watched = watch_mouse_source()?;
        assert_eq!(
            double_presses_until(&mut watched, 1)?,
            [Reported::Withdrawn]
        );
        Ok(())
    })
}

#[test]
fn a_portal_without_the_mouse_settings_withdraws_the_double_press_time() -> Result<(), TestError> {
    test_bus::run(&["DBUS_SESSION_BUS_ADDRESS"], || {
        let _portal_served_for_the_test = serve(HashMap::new())?;
        let mut watched = watch_mouse_source()?;
        assert_eq!(
            double_presses_until(&mut watched, 1)?,
            [Reported::Withdrawn]
        );
        Ok(())
    })
}

#[test]
fn the_double_press_time_follows_changes_of_the_double_click_time() -> Result<(), TestError> {
    test_bus::run(&["DBUS_SESSION_BUS_ADDRESS"], || {
        let service = serve_namespace(NAMESPACE, [("double-click", OwnedValue::from(400))])?;
        let mut watched = watch_mouse_source()?;
        watched.dispatch_until(1)?;
        signal(&service, NAMESPACE, "double-click", OwnedValue::from(250))?;
        watched.dispatch_until(2)?;
        signal(
            &service,
            "other.namespace",
            "double-click",
            OwnedValue::from(100),
        )?;
        signal(&service, NAMESPACE, "speed", OwnedValue::from(0.5))?;
        signal(&service, NAMESPACE, "double-click", OwnedValue::from(0))?;
        watched.dispatch_until(3)?;
        signal(&service, NAMESPACE, "double-click", OwnedValue::from(300))?;
        watched.dispatch_until(4)?;
        signal(&service, NAMESPACE, "double-click", OwnedValue::from(-100))?;
        watched.dispatch_until(5)?;
        signal(&service, NAMESPACE, "double-click", text("fast"))?;
        let expected = [
            milliseconds(400),
            milliseconds(250),
            Reported::Withdrawn,
            milliseconds(300),
            Reported::Withdrawn,
            Reported::Withdrawn,
        ];
        assert_eq!(double_presses_until(&mut watched, 6)?, expected);
        Ok(())
    })
}

#[test]
fn a_session_bus_without_the_settings_portal_reports_nothing() -> Result<(), TestError> {
    test_bus::run(&["DBUS_SESSION_BUS_ADDRESS"], || {
        let reports = Rc::new(RefCell::new(Vec::new()));
        let recorded = Rc::clone(&reports);
        let report: SettingsReporter = Box::new(move |report| recorded.borrow_mut().push(report));
        block_on(watch_mouse(&report))?;
        assert!(reports.borrow().is_empty());
        Ok(())
    })
}
