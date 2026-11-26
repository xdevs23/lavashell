// SPDX-License-Identifier: GPL-3.0-only
use crate::{CopyKey, Error};
use lavashell::enum_values::enum_with_values;
use lavashell::prelude::*;
use lavashell_example_support::{icon, lucide};

enum_with_values! {
    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    pub enum WindowButton {
        Minimize,
        Maximize,
        Restore,
        EnterFullscreen,
        LeaveFullscreen,
    }

    pub const ALL;
}

impl WindowButton {
    pub(crate) const fn name(self) -> CopyKey {
        match self {
            Self::Minimize => CopyKey::Minimize,
            Self::Maximize => CopyKey::Maximize,
            Self::Restore => CopyKey::Restore,
            Self::EnterFullscreen => CopyKey::EnterFullscreen,
            Self::LeaveFullscreen => CopyKey::LeaveFullscreen,
        }
    }

    const fn icon(self) -> &'static lucide::EncodedIcon {
        match self {
            Self::Minimize => &lucide::MINUS,
            Self::Maximize => &lucide::SQUARE,
            Self::Restore => &lucide::COPY,
            Self::EnterFullscreen => &lucide::EXPAND,
            Self::LeaveFullscreen => &lucide::SHRINK,
        }
    }

    pub(crate) const fn request(self) -> WindowRequest {
        match self {
            Self::Minimize => WindowRequest::Minimize,
            Self::Maximize => WindowRequest::SetMaximized(true),
            Self::Restore => WindowRequest::SetMaximized(false),
            Self::EnterFullscreen => WindowRequest::SetFullscreen(true),
            Self::LeaveFullscreen => WindowRequest::SetFullscreen(false),
        }
    }

    const fn is_shown_in(self, state: WindowState) -> bool {
        let fits_state = match self {
            Self::Minimize => true,
            Self::Maximize => !state.maximized,
            Self::Restore => state.maximized,
            Self::EnterFullscreen => !state.fullscreen,
            Self::LeaveFullscreen => state.fullscreen,
        };
        let offered = state
            .capabilities
            .contains(self.request().required_control());
        fits_state && offered
    }
}

#[derive(Clone, Copy)]
pub(crate) struct DecodedWindowButton {
    pub button: WindowButton,
    pub icon: &'static Icon,
}

pub(crate) struct WindowButtons(Vec<DecodedWindowButton>);

impl WindowButtons {
    pub(crate) fn decode() -> Result<Self, Error> {
        let decode = |button: WindowButton| -> Result<_, Error> {
            let icon = icon(button.icon())?;
            Ok(DecodedWindowButton { button, icon })
        };
        WindowButton::ALL
            .into_iter()
            .map(decode)
            .collect::<Result<_, _>>()
            .map(Self)
    }

    pub(crate) fn shown_in(&self, state: WindowState) -> impl Iterator<Item = DecodedWindowButton> {
        (self.0.iter().copied()).filter(move |decoded| decoded.button.is_shown_in(state))
    }
}
