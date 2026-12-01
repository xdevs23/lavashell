// SPDX-License-Identifier: GPL-3.0-only
use lavashell_core::local::LocalReport;
use lavashell_core::platform::{COLOR_SCHEME, ColorScheme};
use lavashell_core::preferences::{CONTRAST, ContrastPreference, MOTION, MotionPreference};
use lavashell_desktop_portal::{PortalError, WatchedNamespace, watch_namespace};
use lavashell_desktop_settings::{DesktopSettingSource, ServiceWatch, SettingsReporter};
use lavashell_enum_values::enum_with_values;
use lavashell_error_chain::message_chain;
use std::collections::HashMap;
use std::str::FromStr;
use std::sync::Arc;

const NAMESPACE: &str = "org.freedesktop.appearance";

#[derive(Debug, thiserror::Error)]
#[error("the portal setting {0:?} is not read")]
struct UnknownPortalKey(String);

enum_with_values! {
    #[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
    enum PortalKey {
        ReducedMotion,
        Contrast,
        ColorScheme,
    }

    const ALL;
}

impl FromStr for PortalKey {
    type Err = UnknownPortalKey;

    fn from_str(key: &str) -> Result<Self, Self::Err> {
        match key {
            "reduced-motion" => Ok(Self::ReducedMotion),
            "contrast" => Ok(Self::Contrast),
            "color-scheme" => Ok(Self::ColorScheme),
            _ => Err(UnknownPortalKey(key.to_owned())),
        }
    }
}

impl PortalKey {
    // https://flatpak.github.io/xdg-desktop-portal/docs/doc-org.freedesktop.portal.Settings.html
    fn report(self, value: Option<u32>) -> LocalReport {
        match (self, value) {
            (Self::ReducedMotion, None) => LocalReport::withdrawn(&MOTION),
            (Self::ReducedMotion, Some(1)) => {
                LocalReport::value(&MOTION, MotionPreference::Reduced)
            }
            (Self::ReducedMotion, Some(_)) => LocalReport::value(&MOTION, MotionPreference::Full),
            (Self::Contrast, None) => LocalReport::withdrawn(&CONTRAST),
            (Self::Contrast, Some(1)) => LocalReport::value(&CONTRAST, ContrastPreference::More),
            (Self::Contrast, Some(_)) => {
                LocalReport::value(&CONTRAST, ContrastPreference::NoPreference)
            }
            (Self::ColorScheme, Some(1)) => LocalReport::value(&COLOR_SCHEME, ColorScheme::Dark),
            (Self::ColorScheme, Some(2)) => LocalReport::value(&COLOR_SCHEME, ColorScheme::Light),
            (Self::ColorScheme, _) => LocalReport::withdrawn(&COLOR_SCHEME),
        }
    }
}

pub struct AppearanceSource;

impl DesktopSettingSource for AppearanceSource {
    fn watch(self: Arc<Self>, report: SettingsReporter) -> ServiceWatch {
        Box::pin(async move {
            if let Err(error) = watch_appearance(&report).await {
                log::info!(
                    "the appearance preferences of the desktop are unavailable: {}",
                    message_chain(error)
                );
            }
        })
    }
}

async fn watch_appearance(report: &SettingsReporter) -> Result<(), PortalError> {
    let Some(WatchedNamespace {
        values,
        mut changes,
    }) = watch_namespace(NAMESPACE).await?
    else {
        return Ok(());
    };
    let present: HashMap<PortalKey, Option<u32>> = (values.iter())
        .filter_map(|(key, value)| Some((key.parse::<PortalKey>().ok()?, value.to_u32())))
        .collect();
    for key in PortalKey::ALL {
        report(key.report(present.get(&key).copied().flatten()));
    }
    while let Some(change) = changes.next_change().await {
        let change = change?;
        if let Ok(key) = change.key.parse::<PortalKey>() {
            report(key.report(change.value.to_u32()));
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests;
