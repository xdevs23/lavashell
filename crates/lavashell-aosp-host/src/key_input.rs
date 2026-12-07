// SPDX-License-Identifier: GPL-3.0-only
#![forbid(unsafe_code)]
use crate::input::InputSerials;
use lavashell_core::keyboard::KeyStroke;
use lavashell_core::ui::InputModifiers;
use lavashell_ids::IdsExhausted;
use lavashell_platform::KeyAction;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct KeyInput {
    pub scan_code: u32,
    pub stroke: KeyStroke,
    pub phase: KeyPhase,
    pub modifiers: InputModifiers,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum KeyPhase {
    Pressed,
    Repeated,
    Released,
}

impl KeyPhase {
    pub(crate) fn action(self, serials: &mut InputSerials) -> Result<KeyAction, IdsExhausted> {
        Ok(match self {
            Self::Pressed => KeyAction::Pressed(serials.issue()?),
            Self::Repeated => KeyAction::Repeated,
            Self::Released => KeyAction::Released,
        })
    }
}
