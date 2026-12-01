// SPDX-License-Identifier: GPL-3.0-only
use std::fmt;

// https://flatpak.github.io/xdg-desktop-portal/docs/window-identifiers.html
const WAYLAND_PREFIX: &str = "wayland:";

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct ExportedWindowIdentifier(String);

impl ExportedWindowIdentifier {
    pub fn wayland(handle: &str) -> Result<Self, ExportedIdentifierRefusal> {
        if handle.is_empty() {
            return Err(ExportedIdentifierRefusal::EmptyHandle);
        }
        if let Some(blank) = handle.chars().find(|c| c.is_whitespace() || c.is_control()) {
            return Err(ExportedIdentifierRefusal::BlankOrControlCharacter(blank));
        }
        Ok(Self([WAYLAND_PREFIX, handle].concat()))
    }

    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl fmt::Display for ExportedWindowIdentifier {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, thiserror::Error)]
pub enum ExportedIdentifierRefusal {
    #[error("the windowing system exported the window under an empty handle")]
    EmptyHandle,
    #[error(
        "the handle the window was exported under contains {0:?}, a blank or control character"
    )]
    BlankOrControlCharacter(char),
}

#[cfg(test)]
mod tests;
