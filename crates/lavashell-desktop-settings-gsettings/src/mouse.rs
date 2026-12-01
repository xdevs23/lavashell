// SPDX-License-Identifier: GPL-3.0-only
use lavashell_core::local::LocalReport;
use lavashell_core::platform::DOUBLE_PRESS;
use lavashell_desktop_portal::{PortalError, SettingValue, WatchedNamespace, watch_namespace};
use lavashell_desktop_settings::{DesktopSettingSource, ServiceWatch, SettingsReporter};
use lavashell_enum_values::enum_with_values;
use lavashell_error_chain::message_chain;
use std::collections::HashMap;
use std::str::FromStr;
use std::sync::Arc;
use std::time::Duration;

const NAMESPACE: &str = "org.gnome.desktop.peripherals.mouse";

#[derive(Debug, thiserror::Error)]
#[error("the mouse setting {0:?} is not read")]
struct UnknownMouseKey(String);

#[derive(Debug, PartialEq, Eq, thiserror::Error)]
enum UnusableDoubleClickTime {
    #[error("the double-click time of the desktop is not a 32-bit integer")]
    NotAnInteger,
    #[error("the double-click time of the desktop is {0} ms, which is not a positive time")]
    NotPositive(i32),
}

enum_with_values! {
    #[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
    enum MouseKey {
        DoubleClick,
    }

    const ALL;
}

impl FromStr for MouseKey {
    type Err = UnknownMouseKey;

    fn from_str(key: &str) -> Result<Self, Self::Err> {
        match key {
            "double-click" => Ok(Self::DoubleClick),
            _ => Err(UnknownMouseKey(key.to_owned())),
        }
    }
}

impl MouseKey {
    fn report(self, value: Option<&SettingValue>) -> LocalReport {
        match self {
            Self::DoubleClick => match value.map(double_click_time) {
                Some(Ok(time)) => LocalReport::value(&DOUBLE_PRESS, time),
                Some(Err(unusable)) => {
                    log::warn!("{unusable}");
                    LocalReport::withdrawn(&DOUBLE_PRESS)
                }
                None => LocalReport::withdrawn(&DOUBLE_PRESS),
            },
        }
    }
}

fn double_click_time(value: &SettingValue) -> Result<Duration, UnusableDoubleClickTime> {
    let milliseconds = value
        .to_i32()
        .ok_or(UnusableDoubleClickTime::NotAnInteger)?;
    u64::try_from(milliseconds)
        .ok()
        .filter(|&positive| positive > 0)
        .map(Duration::from_millis)
        .ok_or(UnusableDoubleClickTime::NotPositive(milliseconds))
}

pub struct MouseSource;

impl DesktopSettingSource for MouseSource {
    fn watch(self: Arc<Self>, report: SettingsReporter) -> ServiceWatch {
        Box::pin(async move {
            if let Err(error) = watch_mouse(&report).await {
                log::info!(
                    "the mouse settings of the desktop are unavailable: {}",
                    message_chain(error)
                );
            }
        })
    }
}

async fn watch_mouse(report: &SettingsReporter) -> Result<(), PortalError> {
    let Some(WatchedNamespace {
        values,
        mut changes,
    }) = watch_namespace(NAMESPACE).await?
    else {
        return Ok(());
    };
    let present: HashMap<MouseKey, &SettingValue> = (values.iter())
        .filter_map(|(key, value)| Some((key.parse::<MouseKey>().ok()?, value)))
        .collect();
    for key in MouseKey::ALL {
        report(key.report(present.get(&key).copied()));
    }
    while let Some(change) = changes.next_change().await {
        let change = change?;
        if let Ok(key) = change.key.parse::<MouseKey>() {
            report(key.report(Some(&change.value)));
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests;
