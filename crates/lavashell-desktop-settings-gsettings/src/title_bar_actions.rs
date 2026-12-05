// SPDX-License-Identifier: GPL-3.0-only
use lavashell_core::local::LocalReport;
use lavashell_core::window::{DragRegionPress, WindowControl};
use lavashell_desktop_portal::{PortalError, SettingValue, watch_keys};
use lavashell_desktop_settings::{DesktopSettingSource, ServiceWatch, SettingsReporter};
use lavashell_enum_values::enum_with_values;
use lavashell_error_chain::message_chain;
use std::str::FromStr;
use std::sync::Arc;

pub(crate) const NAMESPACE: &str = "org.gnome.desktop.wm.preferences";

#[derive(Debug, thiserror::Error)]
#[error("the window manager setting {0:?} is not read")]
struct UnknownWindowManagerKey(String);

#[derive(Debug, PartialEq, Eq, thiserror::Error)]
#[error("the title-bar action {0:?} is unknown")]
struct UnknownTitleBarAction(String);

#[derive(Debug, PartialEq, Eq, thiserror::Error)]
enum UnusableTitleBarAction {
    #[error("the action of the desktop for a {0:?} click on a title bar is not text")]
    NotText(TitleBarClick),
    #[error("the action of the desktop for a {0:?} click on a title bar is unusable")]
    Unknown(TitleBarClick, #[source] UnknownTitleBarAction),
}

enum_with_values! {
    #[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
    enum TitleBarClick {
        Double,
        Right,
        Middle,
    }

    const ALL;
}

impl FromStr for TitleBarClick {
    type Err = UnknownWindowManagerKey;

    fn from_str(key: &str) -> Result<Self, Self::Err> {
        match key {
            "action-double-click-titlebar" => Ok(Self::Double),
            "action-right-click-titlebar" => Ok(Self::Right),
            "action-middle-click-titlebar" => Ok(Self::Middle),
            _ => Err(UnknownWindowManagerKey(key.to_owned())),
        }
    }
}

impl TitleBarClick {
    const fn press(self) -> DragRegionPress {
        match self {
            Self::Double => DragRegionPress::DoublePress,
            Self::Right => DragRegionPress::Secondary,
            Self::Middle => DragRegionPress::Tertiary,
        }
    }

    fn action(self, value: &SettingValue) -> Result<TitleBarAction, UnusableTitleBarAction> {
        (value.as_str())
            .ok_or(UnusableTitleBarAction::NotText(self))?
            .parse()
            .map_err(|unknown| UnusableTitleBarAction::Unknown(self, unknown))
    }

    fn report(self, value: Option<&SettingValue>) -> LocalReport {
        let control = self.press().control();
        match value.map(|value| self.action(value)) {
            Some(Ok(action)) => LocalReport::value(control, action.window_control()),
            Some(Err(unusable)) => {
                log::warn!("{}", message_chain(unusable));
                LocalReport::withdrawn(control)
            }
            None => LocalReport::withdrawn(control),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum TitleBarAction {
    ToggleShade,
    ToggleMaximize,
    ToggleMaximizeHorizontally,
    ToggleMaximizeVertically,
    Minimize,
    NoAction,
    Lower,
    Menu,
}

// https://gitlab.gnome.org/GNOME/gsettings-desktop-schemas/-/blob/51.0/headers/gdesktop-enums.h
impl FromStr for TitleBarAction {
    type Err = UnknownTitleBarAction;

    fn from_str(action: &str) -> Result<Self, Self::Err> {
        match action {
            "toggle-shade" => Ok(Self::ToggleShade),
            "toggle-maximize" => Ok(Self::ToggleMaximize),
            "toggle-maximize-horizontally" => Ok(Self::ToggleMaximizeHorizontally),
            "toggle-maximize-vertically" => Ok(Self::ToggleMaximizeVertically),
            "minimize" => Ok(Self::Minimize),
            "none" => Ok(Self::NoAction),
            "lower" => Ok(Self::Lower),
            "menu" => Ok(Self::Menu),
            _ => Err(UnknownTitleBarAction(action.to_owned())),
        }
    }
}

impl TitleBarAction {
    const fn window_control(self) -> Option<WindowControl> {
        match self {
            Self::ToggleMaximize => Some(WindowControl::Maximize),
            Self::Minimize => Some(WindowControl::Minimize),
            Self::Menu => Some(WindowControl::WindowMenu),
            Self::ToggleShade
            | Self::ToggleMaximizeHorizontally
            | Self::ToggleMaximizeVertically
            | Self::NoAction
            | Self::Lower => None,
        }
    }
}

pub struct TitleBarActionsSource;

impl DesktopSettingSource for TitleBarActionsSource {
    fn watch(self: Arc<Self>, report: SettingsReporter) -> ServiceWatch {
        Box::pin(async move {
            if let Err(error) = watch_title_bar_actions(&report).await {
                log::info!(
                    "the title-bar actions of the desktop are unavailable: {}",
                    message_chain(error)
                );
            }
        })
    }
}

async fn watch_title_bar_actions(report: &SettingsReporter) -> Result<(), PortalError> {
    watch_keys(NAMESPACE, &TitleBarClick::ALL, |click, value| {
        report(click.report(value));
    })
    .await
}

#[cfg(test)]
mod tests;
