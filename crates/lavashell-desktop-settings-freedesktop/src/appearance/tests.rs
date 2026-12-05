// SPDX-License-Identifier: GPL-3.0-only
use super::*;
use crate::test_error::TestError;
use calloop::{EventLoop, channel};
use futures_lite::future::block_on;
use lavashell_test_fixtures::test_portal::{
    TestSettingChange, TestSettingsPortal, emit_setting_changed,
};
use lavashell_test_fixtures::{FrameFailure, ReportReading, Reported, read_report, test_bus};
use std::collections::HashMap;
use zbus::Connection;
use zbus::zvariant::OwnedValue;

type ExpectedLocals = (
    Reported<MotionPreference>,
    Reported<ContrastPreference>,
    Reported<ColorScheme>,
);

#[derive(Debug)]
struct ReadLocals {
    motion: ReportReading<MotionPreference>,
    contrast: ReportReading<ContrastPreference>,
    color_scheme: ReportReading<ColorScheme>,
}

impl PartialEq<ExpectedLocals> for ReadLocals {
    fn eq(&self, (motion, contrast, color_scheme): &ExpectedLocals) -> bool {
        self.motion == *motion && self.contrast == *contrast && self.color_scheme == *color_scheme
    }
}

fn read(report: &LocalReport) -> Result<ReadLocals, FrameFailure> {
    Ok(ReadLocals {
        motion: read_report(report, &MOTION)?,
        contrast: read_report(report, &CONTRAST)?,
        color_scheme: read_report(report, &COLOR_SCHEME)?,
    })
}

fn motion(read: Reported<MotionPreference>) -> ExpectedLocals {
    (read, Reported::OtherLocal, Reported::OtherLocal)
}

fn contrast(read: Reported<ContrastPreference>) -> ExpectedLocals {
    (Reported::OtherLocal, read, Reported::OtherLocal)
}

fn color_scheme(read: Reported<ColorScheme>) -> ExpectedLocals {
    (Reported::OtherLocal, Reported::OtherLocal, read)
}

#[test]
fn each_portal_key_reports_its_local() -> Result<(), FrameFailure> {
    let reported = |key: PortalKey, value| read(&key.report(value));
    for (value, preference) in [(1, MotionPreference::Reduced), (0, MotionPreference::Full)] {
        let expected = motion(Reported::Value(preference));
        assert_eq!(reported(PortalKey::ReducedMotion, Some(value))?, expected);
    }
    for (value, preference) in [
        (1, ContrastPreference::More),
        (42, ContrastPreference::NoPreference),
    ] {
        let expected = contrast(Reported::Value(preference));
        assert_eq!(reported(PortalKey::Contrast, Some(value))?, expected);
    }
    for (value, scheme) in [
        (Some(1), Reported::Value(ColorScheme::Dark)),
        (Some(2), Reported::Value(ColorScheme::Light)),
        (Some(0), Reported::Withdrawn),
        (Some(3), Reported::Withdrawn),
    ] {
        assert_eq!(
            reported(PortalKey::ColorScheme, value)?,
            color_scheme(scheme)
        );
    }
    Ok(())
}

#[test]
fn a_portal_key_without_a_number_withdraws_its_local() -> Result<(), FrameFailure> {
    let withdrawn = (PortalKey::ALL.into_iter())
        .map(|key| read(&key.report(None)))
        .collect::<Result<Vec<_>, _>>()?;
    let expected = [
        motion(Reported::Withdrawn),
        contrast(Reported::Withdrawn),
        color_scheme(Reported::Withdrawn),
    ];
    assert_eq!(withdrawn, expected);
    Ok(())
}

#[test]
fn appearance_follows_the_portal_settings_on_the_session_bus() -> Result<(), TestError> {
    test_bus::run(&["DBUS_SESSION_BUS_ADDRESS"], child)
}

#[derive(Default)]
struct Updates {
    events: Vec<LocalReport>,
    ended: Option<TestError>,
}

fn dispatch_until(
    loop_: &mut EventLoop<Updates>,
    updates: &mut Updates,
    count: usize,
) -> Result<(), TestError> {
    while updates.events.len() < count {
        if let Some(ended) = updates.ended.take() {
            return Err(ended);
        }
        loop_.dispatch(None, updates)?;
    }
    Ok(())
}

fn signal(
    connection: &Connection,
    namespace: &'static str,
    key: &'static str,
    value: u32,
) -> Result<(), TestError> {
    block_on(emit_setting_changed(
        connection,
        &TestSettingChange {
            namespace,
            key,
            value: OwnedValue::from(value),
        },
    ))?;
    Ok(())
}

fn child() -> Result<(), TestError> {
    let service = block_on(
        TestSettingsPortal {
            read_all_reply: Ok(HashMap::from([(
                NAMESPACE.into(),
                HashMap::from([
                    ("contrast".into(), OwnedValue::from(1u32)),
                    ("reduced-motion".into(), OwnedValue::from(0u32)),
                    ("color-scheme".into(), OwnedValue::from(true)),
                ]),
            )])),
            changed_before_reply: vec![TestSettingChange {
                namespace: NAMESPACE,
                key: "contrast",
                value: OwnedValue::from(0u32),
            }],
        }
        .serve(),
    )?;
    let mut loop_: EventLoop<Updates> = EventLoop::try_new()?;
    let (sender, receiver) = channel::channel::<LocalReport>();
    let receipt = loop_
        .handle()
        .insert_source(receiver, |event, (), updates| {
            let channel::Event::Msg(update) = event else {
                if updates.ended.is_none() {
                    updates.ended = Some(TestError::UpdatesClosed);
                }
                return;
            };
            updates.events.push(update);
        })?;
    let (executor, scheduler) = calloop::futures::executor::<()>()?;
    let watch = loop_.handle().insert_source(executor, |(), (), updates| {
        updates.ended = Some(TestError::WatchEnded);
    })?;
    let report: SettingsReporter = Box::new(move |event| {
        let _ended_test_stops_reading_updates = sender.send(event);
    });
    scheduler
        .schedule(Arc::new(AppearanceSource).watch(report))
        .map_err(TestError::ScheduleWatch)?;
    let mut updates = Updates::default();
    dispatch_until(&mut loop_, &mut updates, 3)?;
    signal(&service, NAMESPACE, "reduced-motion", 1)?;
    dispatch_until(&mut loop_, &mut updates, 4)?;
    signal(&service, NAMESPACE, "contrast", 42)?;
    dispatch_until(&mut loop_, &mut updates, 5)?;
    signal(&service, "other.namespace", "contrast", 1)?;
    signal(&service, NAMESPACE, "reduced-motion", 0)?;
    dispatch_until(&mut loop_, &mut updates, 6)?;
    let read = (updates.events.iter())
        .map(read)
        .collect::<Result<Vec<_>, _>>()?;
    let expected = [
        motion(Reported::Value(MotionPreference::Full)),
        contrast(Reported::Value(ContrastPreference::More)),
        color_scheme(Reported::Withdrawn),
        motion(Reported::Value(MotionPreference::Reduced)),
        contrast(Reported::Value(ContrastPreference::NoPreference)),
        motion(Reported::Value(MotionPreference::Full)),
    ];
    assert_eq!(read, expected);
    loop_.handle().remove(watch);
    loop_.handle().remove(receipt);
    drop(service);
    let ignore: SettingsReporter = Box::new(drop::<LocalReport>);
    assert!(block_on(watch_appearance(&ignore)).is_ok());
    Ok(())
}
