// SPDX-License-Identifier: GPL-3.0-only
use super::WindowControl;
use crate::local::HostLocal;
use lavashell_enum_values::enum_with_values;

enum_with_values! {
    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    pub enum DragRegionPress {
        DoublePress,
        Secondary,
        Tertiary,
    }

    pub const ALL;
}

static DOUBLE_PRESS_CONTROL: HostLocal<Option<WindowControl>> =
    HostLocal::new(|| Some(WindowControl::Maximize));
static SECONDARY_PRESS_CONTROL: HostLocal<Option<WindowControl>> =
    HostLocal::new(|| Some(WindowControl::WindowMenu));
static TERTIARY_PRESS_CONTROL: HostLocal<Option<WindowControl>> = HostLocal::new(|| None);

impl DragRegionPress {
    #[must_use]
    pub fn control(self) -> &'static HostLocal<Option<WindowControl>> {
        match self {
            Self::DoublePress => &DOUBLE_PRESS_CONTROL,
            Self::Secondary => &SECONDARY_PRESS_CONTROL,
            Self::Tertiary => &TERTIARY_PRESS_CONTROL,
        }
    }
}

#[cfg(test)]
mod tests;
