// SPDX-License-Identifier: GPL-3.0-only
use crate::test_error::TestError;
use calloop::{EventLoop, channel};
use futures_lite::future::block_on;
use lavashell_core::local::LocalReport;
use lavashell_desktop_portal::test_portal::{
    TestSettingChange, TestSettingsPortal, emit_setting_changed,
};
use lavashell_desktop_settings::{DesktopSettingSource, SettingsReporter};
use std::collections::HashMap;
use std::sync::Arc;
use zbus::Connection;
use zbus::zvariant::{OwnedValue, Str};

#[derive(Default)]
struct Updates {
    reports: Vec<LocalReport>,
    ended: Option<TestError>,
}

pub(crate) struct WatchedSource {
    loop_: EventLoop<'static, Updates>,
    updates: Updates,
}

impl WatchedSource {
    pub(crate) fn start(source: Arc<dyn DesktopSettingSource>) -> Result<Self, TestError> {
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
            .schedule(source.watch(report))
            .map_err(TestError::ScheduleWatch)?;
        Ok(Self {
            loop_,
            updates: Updates::default(),
        })
    }

    pub(crate) fn dispatch_until(&mut self, count: usize) -> Result<(), TestError> {
        while self.updates.reports.len() < count {
            if let Some(ended) = self.updates.ended.take() {
                return Err(ended);
            }
            self.loop_.dispatch(None, &mut self.updates)?;
        }
        Ok(())
    }

    pub(crate) fn reports_until(&mut self, count: usize) -> Result<&[LocalReport], TestError> {
        self.dispatch_until(count)?;
        Ok(&self.updates.reports)
    }
}

pub(crate) fn serve(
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

pub(crate) fn serve_namespace(
    namespace: &'static str,
    settings: impl IntoIterator<Item = (&'static str, OwnedValue)>,
) -> Result<Connection, TestError> {
    serve(HashMap::from([(
        namespace.to_owned(),
        (settings.into_iter())
            .map(|(key, value)| (key.to_owned(), value))
            .collect(),
    )]))
}

pub(crate) fn signal(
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

pub(crate) fn text(value: &'static str) -> OwnedValue {
    OwnedValue::from(Str::from(value))
}
