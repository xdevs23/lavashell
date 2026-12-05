// SPDX-License-Identifier: GPL-3.0-only
use super::*;
use crate::test_error::TestError;
use crate::test_watch::{WatchedSource, serve, serve_namespace, signal, text};
use futures_lite::future::block_on;
use lavashell_test_fixtures::{FrameFailure, ReportReading, Reported, read_report, test_bus};
use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;
use zbus::zvariant::{ObjectPath, OwnedValue};

type PressControl = (DragRegionPress, Reported<Option<WindowControl>>);

#[derive(Debug)]
struct PressReading {
    press: DragRegionPress,
    reading: ReportReading<Option<WindowControl>>,
}

impl PartialEq<PressControl> for PressReading {
    fn eq(&self, (press, reported): &PressControl) -> bool {
        self.press == *press && self.reading == *reported
    }
}

const DOUBLE_CLICK: &str = "action-double-click-titlebar";
const RIGHT_CLICK: &str = "action-right-click-titlebar";
const MIDDLE_CLICK: &str = "action-middle-click-titlebar";

fn reported_control(
    click: TitleBarClick,
    value: Option<OwnedValue>,
) -> Result<ReportReading<Option<WindowControl>>, FrameFailure> {
    let value = value.map(SettingValue::from);
    read_report(&click.report(value.as_ref()), click.press().control())
}

fn press_control(report: &LocalReport) -> Result<PressReading, TestError> {
    for press in DragRegionPress::ALL {
        let reading = read_report(report, press.control())?;
        if reading != Reported::OtherLocal {
            return Ok(PressReading { press, reading });
        }
    }
    Err(TestError::OtherLocal)
}

fn control(press: DragRegionPress, control: Option<WindowControl>) -> PressControl {
    (press, Reported::Value(control))
}

fn withdrawn(press: DragRegionPress) -> PressControl {
    (press, Reported::Withdrawn)
}

#[test]
fn each_title_bar_click_reports_the_control_of_its_own_press() -> Result<(), FrameFailure> {
    for (click, press) in [
        (TitleBarClick::Double, DragRegionPress::DoublePress),
        (TitleBarClick::Right, DragRegionPress::Secondary),
        (TitleBarClick::Middle, DragRegionPress::Tertiary),
    ] {
        let report = click.report(Some(&SettingValue::from(text("minimize"))));
        for other in DragRegionPress::ALL {
            let expected = if other == press {
                Reported::Value(Some(WindowControl::Minimize))
            } else {
                Reported::OtherLocal
            };
            assert_eq!(read_report(&report, other.control())?, expected);
        }
    }
    Ok(())
}

#[test]
fn an_action_with_a_window_control_reports_that_control() -> Result<(), FrameFailure> {
    for click in TitleBarClick::ALL {
        for (action, expected) in [
            ("toggle-maximize", WindowControl::Maximize),
            ("minimize", WindowControl::Minimize),
            ("menu", WindowControl::WindowMenu),
        ] {
            assert_eq!(
                reported_control(click, Some(text(action)))?,
                Reported::Value(Some(expected))
            );
        }
    }
    Ok(())
}

#[test]
fn an_action_without_a_window_control_reports_no_control() -> Result<(), FrameFailure> {
    for click in TitleBarClick::ALL {
        for action in [
            "none",
            "lower",
            "toggle-shade",
            "toggle-maximize-horizontally",
            "toggle-maximize-vertically",
        ] {
            assert_eq!(
                reported_control(click, Some(text(action)))?,
                Reported::Value(None)
            );
        }
    }
    Ok(())
}

#[test]
fn an_unknown_action_withdraws_the_control_of_its_press() -> Result<(), FrameFailure> {
    for click in TitleBarClick::ALL {
        for action in ["", "maximize", "Toggle-Maximize", " menu", "menu "] {
            let value = SettingValue::from(text(action));
            assert_eq!(
                click.action(&value),
                Err(UnusableTitleBarAction::Unknown(
                    click,
                    UnknownTitleBarAction(action.to_owned())
                ))
            );
            assert_eq!(
                read_report(&click.report(Some(&value)), click.press().control())?,
                Reported::Withdrawn
            );
        }
    }
    Ok(())
}

#[test]
fn an_action_that_is_not_text_withdraws_the_control_of_its_press() -> Result<(), FrameFailure> {
    for click in TitleBarClick::ALL {
        for value in [
            OwnedValue::from(1u32),
            OwnedValue::from(7i32),
            OwnedValue::from(true),
            OwnedValue::from(ObjectPath::from_static_str_unchecked("/menu")),
        ] {
            let setting = SettingValue::from(value);
            assert_eq!(
                click.action(&setting),
                Err(UnusableTitleBarAction::NotText(click))
            );
            assert_eq!(
                read_report(&click.report(Some(&setting)), click.press().control())?,
                Reported::Withdrawn
            );
        }
    }
    Ok(())
}

#[test]
fn a_missing_action_withdraws_the_control_of_its_press() -> Result<(), FrameFailure> {
    for click in TitleBarClick::ALL {
        assert_eq!(reported_control(click, None)?, Reported::Withdrawn);
    }
    Ok(())
}

fn watch_title_bar_source() -> Result<WatchedSource, TestError> {
    WatchedSource::start(Arc::new(TitleBarActionsSource))
}

fn press_controls_until(
    watched: &mut WatchedSource,
    count: usize,
) -> Result<Vec<PressReading>, TestError> {
    (watched.reports_until(count)?.iter())
        .map(press_control)
        .collect()
}

#[test]
fn the_title_bar_actions_on_the_session_bus_are_reported_as_the_controls_of_the_presses()
-> Result<(), TestError> {
    test_bus::run(&["DBUS_SESSION_BUS_ADDRESS"], || {
        let _portal_served_for_the_test = serve_namespace(
            NAMESPACE,
            [
                (DOUBLE_CLICK, text("minimize")),
                (RIGHT_CLICK, text("toggle-maximize")),
                (MIDDLE_CLICK, text("lower")),
                ("button-layout", text("appmenu:close")),
            ],
        )?;
        let mut watched = watch_title_bar_source()?;
        assert_eq!(
            press_controls_until(&mut watched, 3)?,
            [
                control(DragRegionPress::DoublePress, Some(WindowControl::Minimize)),
                control(DragRegionPress::Secondary, Some(WindowControl::Maximize)),
                control(DragRegionPress::Tertiary, None),
            ]
        );
        Ok(())
    })
}

#[test]
fn title_bar_settings_without_an_action_withdraw_only_the_control_of_its_press()
-> Result<(), TestError> {
    test_bus::run(&["DBUS_SESSION_BUS_ADDRESS"], || {
        let _portal_served_for_the_test = serve_namespace(
            NAMESPACE,
            [(DOUBLE_CLICK, text("none")), (MIDDLE_CLICK, text("menu"))],
        )?;
        let mut watched = watch_title_bar_source()?;
        assert_eq!(
            press_controls_until(&mut watched, 3)?,
            [
                control(DragRegionPress::DoublePress, None),
                withdrawn(DragRegionPress::Secondary),
                control(DragRegionPress::Tertiary, Some(WindowControl::WindowMenu)),
            ]
        );
        Ok(())
    })
}

#[test]
fn a_portal_without_the_window_manager_settings_withdraws_every_control() -> Result<(), TestError> {
    test_bus::run(&["DBUS_SESSION_BUS_ADDRESS"], || {
        let _portal_served_for_the_test = serve(HashMap::new())?;
        let mut watched = watch_title_bar_source()?;
        assert_eq!(
            press_controls_until(&mut watched, 3)?,
            DragRegionPress::ALL.map(withdrawn)
        );
        Ok(())
    })
}

#[test]
fn each_control_follows_changes_of_its_own_title_bar_action() -> Result<(), TestError> {
    test_bus::run(&["DBUS_SESSION_BUS_ADDRESS"], || {
        let service = serve_namespace(
            NAMESPACE,
            [
                (DOUBLE_CLICK, text("toggle-maximize")),
                (RIGHT_CLICK, text("menu")),
                (MIDDLE_CLICK, text("none")),
            ],
        )?;
        let mut watched = watch_title_bar_source()?;
        watched.dispatch_until(3)?;
        signal(&service, NAMESPACE, RIGHT_CLICK, text("minimize"))?;
        signal(&service, "other.namespace", MIDDLE_CLICK, text("menu"))?;
        signal(&service, NAMESPACE, "button-layout", text("close"))?;
        signal(&service, NAMESPACE, MIDDLE_CLICK, text("menu"))?;
        signal(&service, NAMESPACE, DOUBLE_CLICK, text("none"))?;
        signal(&service, NAMESPACE, DOUBLE_CLICK, text("maximize"))?;
        signal(&service, NAMESPACE, RIGHT_CLICK, OwnedValue::from(7u32))?;
        signal(&service, NAMESPACE, DOUBLE_CLICK, text("toggle-maximize"))?;
        let changes = press_controls_until(&mut watched, 9)?.split_off(3);
        assert_eq!(
            changes,
            [
                control(DragRegionPress::Secondary, Some(WindowControl::Minimize)),
                control(DragRegionPress::Tertiary, Some(WindowControl::WindowMenu)),
                control(DragRegionPress::DoublePress, None),
                withdrawn(DragRegionPress::DoublePress),
                withdrawn(DragRegionPress::Secondary),
                control(DragRegionPress::DoublePress, Some(WindowControl::Maximize)),
            ]
        );
        Ok(())
    })
}

#[test]
fn a_session_bus_without_the_settings_portal_reports_nothing() -> Result<(), TestError> {
    test_bus::run(&["DBUS_SESSION_BUS_ADDRESS"], || {
        let reports = Rc::new(RefCell::new(Vec::new()));
        let recorded = Rc::clone(&reports);
        let report: SettingsReporter = Box::new(move |report| recorded.borrow_mut().push(report));
        block_on(watch_title_bar_actions(&report))?;
        assert!(reports.borrow().is_empty());
        Ok(())
    })
}
