// SPDX-License-Identifier: GPL-3.0-only
use super::*;
use crate::test_error::TestError;
use calloop::{EventLoop, channel};
use futures_lite::future::block_on;
use lavashell_core::local::fixture::{Reported, read_report};
use lavashell_desktop_portal::test_portal::{
    TestSettingChange, TestSettingsPortal, emit_setting_changed,
};
use lavashell_test_fixtures::test_bus;
use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;
use zbus::Connection;
use zbus::zvariant::{OwnedValue, Str};

fn reported_double_press(value: Option<OwnedValue>) -> Reported<Duration> {
    let value = value.map(SettingValue::from);
    read_report(&MouseKey::DoubleClick.report(value.as_ref()), &DOUBLE_PRESS)
}

fn milliseconds(count: u64) -> Reported<Duration> {
    Reported::Value(Duration::from_millis(count))
}

fn text(value: &'static str) -> OwnedValue {
    OwnedValue::from(Str::from(value))
}

#[test]
fn a_positive_double_click_time_reports_the_double_press_time_in_milliseconds() {
    for (setting, expected) in [(1, 1), (400, 400), (i32::MAX, 2_147_483_647)] {
        assert_eq!(
            reported_double_press(Some(OwnedValue::from(setting))),
            milliseconds(expected)
        );
    }
}

#[test]
fn a_double_click_time_that_is_not_positive_withdraws_the_double_press_time() {
    for milliseconds in [0, -100, i32::MIN] {
        let value = SettingValue::from(OwnedValue::from(milliseconds));
        assert_eq!(
            double_click_time(&value),
            Err(UnusableDoubleClickTime::NotPositive(milliseconds))
        );
        assert_eq!(
            reported_double_press(Some(OwnedValue::from(milliseconds))),
            Reported::Withdrawn
        );
    }
}

#[test]
fn a_double_click_time_that_is_not_a_32_bit_integer_withdraws_the_double_press_time() {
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
            read_report(&MouseKey::DoubleClick.report(Some(&setting)), &DOUBLE_PRESS),
            Reported::Withdrawn
        );
    }
}

#[test]
fn a_missing_double_click_time_withdraws_the_double_press_time() {
    assert_eq!(reported_double_press(None), Reported::Withdrawn);
}

#[derive(Default)]
struct Updates {
    reports: Vec<LocalReport>,
    ended: Option<TestError>,
}

struct WatchedMouse {
    loop_: EventLoop<'static, Updates>,
    updates: Updates,
}

impl WatchedMouse {
    fn start() -> Result<Self, TestError> {
        let loop_: EventLoop<Updates> = EventLoop::try_new()?;
        let (sender, receiver) = channel::channel::<LocalReport>();
        let _reports_end_with_the_loop =
            loop_
                .handle()
                .insert_source(receiver, |event, (), updates| {
                    let channel::Event::Msg(report) = event else {
                        if updates.ended.is_none() {
                            updates.ended = Some(TestError::UpdatesClosed);
                        }
                        return;
                    };
                    updates.reports.push(report);
                })?;
        let (executor, scheduler) = calloop::futures::executor::<()>()?;
        let _watch_ends_with_the_loop =
            loop_.handle().insert_source(executor, |(), (), updates| {
                updates.ended = Some(TestError::WatchEnded);
            })?;
        let report: SettingsReporter = Box::new(move |report| {
            let _ended_test_stops_reading_updates = sender.send(report);
        });
        scheduler
            .schedule(Arc::new(MouseSource).watch(report))
            .map_err(TestError::ScheduleWatch)?;
        Ok(Self {
            loop_,
            updates: Updates::default(),
        })
    }

    fn dispatch_until(&mut self, count: usize) -> Result<(), TestError> {
        while self.updates.reports.len() < count {
            if let Some(ended) = self.updates.ended.take() {
                return Err(ended);
            }
            self.loop_.dispatch(None, &mut self.updates)?;
        }
        Ok(())
    }

    fn double_presses_until(&mut self, count: usize) -> Result<Vec<Reported<Duration>>, TestError> {
        self.dispatch_until(count)?;
        Ok((self.updates.reports.iter())
            .map(|report| read_report(report, &DOUBLE_PRESS))
            .collect())
    }
}

fn serve(
    namespaces: HashMap<String, HashMap<String, OwnedValue>>,
) -> Result<Connection, TestError> {
    Ok(block_on(
        TestSettingsPortal {
            read_all_reply: Ok(namespaces),
            changed_before_reply: Vec::new(),
        }
        .serve(),
    )?)
}

fn serve_mouse_settings(
    settings: impl IntoIterator<Item = (&'static str, OwnedValue)>,
) -> Result<Connection, TestError> {
    serve(HashMap::from([(
        NAMESPACE.to_owned(),
        (settings.into_iter())
            .map(|(key, value)| (key.to_owned(), value))
            .collect(),
    )]))
}

fn signal(
    connection: &Connection,
    namespace: &'static str,
    key: &'static str,
    value: OwnedValue,
) -> Result<(), TestError> {
    block_on(emit_setting_changed(
        connection,
        &TestSettingChange {
            namespace,
            key,
            value,
        },
    ))?;
    Ok(())
}

#[test]
fn the_double_click_time_on_the_session_bus_is_reported_as_the_double_press_time()
-> Result<(), TestError> {
    test_bus::run(&["DBUS_SESSION_BUS_ADDRESS"], || {
        let _portal_served_for_the_test = serve_mouse_settings([
            ("double-click", OwnedValue::from(400)),
            ("speed", OwnedValue::from(0.5)),
        ])?;
        let mut watched = WatchedMouse::start()?;
        assert_eq!(watched.double_presses_until(1)?, [milliseconds(400)]);
        Ok(())
    })
}

#[test]
fn mouse_settings_without_the_double_click_time_withdraw_the_double_press_time()
-> Result<(), TestError> {
    test_bus::run(&["DBUS_SESSION_BUS_ADDRESS"], || {
        let _portal_served_for_the_test = serve_mouse_settings([("speed", OwnedValue::from(0.5))])?;
        let mut watched = WatchedMouse::start()?;
        assert_eq!(watched.double_presses_until(1)?, [Reported::Withdrawn]);
        Ok(())
    })
}

#[test]
fn a_portal_without_the_mouse_settings_withdraws_the_double_press_time() -> Result<(), TestError> {
    test_bus::run(&["DBUS_SESSION_BUS_ADDRESS"], || {
        let _portal_served_for_the_test = serve(HashMap::new())?;
        let mut watched = WatchedMouse::start()?;
        assert_eq!(watched.double_presses_until(1)?, [Reported::Withdrawn]);
        Ok(())
    })
}

#[test]
fn the_double_press_time_follows_changes_of_the_double_click_time() -> Result<(), TestError> {
    test_bus::run(&["DBUS_SESSION_BUS_ADDRESS"], || {
        let service = serve_mouse_settings([("double-click", OwnedValue::from(400))])?;
        let mut watched = WatchedMouse::start()?;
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
        assert_eq!(watched.double_presses_until(6)?, expected);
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
