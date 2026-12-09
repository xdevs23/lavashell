// SPDX-License-Identifier: GPL-3.0-only
use super::output::{HostOutput, view};
use crate::key::{KeyPhase, Keyup, TranslatedKey};
use lavashell_core::keyboard::KeyStroke;
use lavashell_core::surface::SurfaceId;
use lavashell_core::ui::InputModifiers;
use lavashell_ids::IdsExhausted;
use lavashell_platform::{DeviceEvent, InputSerials, KeyAction, KeyboardDevice};
use std::collections::BTreeMap;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum ReportedFocus {
    NotYet,
    On(SurfaceId),
    Off,
}

#[derive(Debug)]
struct HeldKey {
    stroke: KeyStroke,
    keyup: Keyup,
}

#[derive(Debug)]
pub(super) struct HostKeyboard {
    keyboard: KeyboardDevice,
    focused: bool,
    reported: ReportedFocus,
    modifiers: InputModifiers,
    held: BTreeMap<u32, HeldKey>,
}

impl HostKeyboard {
    pub(super) fn new(keyboard: KeyboardDevice) -> Self {
        Self {
            keyboard,
            focused: false,
            reported: ReportedFocus::NotYet,
            modifiers: InputModifiers::default(),
            held: BTreeMap::new(),
        }
    }

    pub(super) fn focused_surface(&self) -> Option<SurfaceId> {
        match self.reported {
            ReportedFocus::On(surface) => Some(surface),
            ReportedFocus::NotYet | ReportedFocus::Off => None,
        }
    }

    pub(super) fn change_focus(
        &mut self,
        focused: bool,
        shown: Option<SurfaceId>,
    ) -> Vec<HostOutput> {
        self.focused = focused;
        self.follow(shown)
    }

    pub(super) fn follow(&mut self, shown: Option<SurfaceId>) -> Vec<HostOutput> {
        let surface = shown.filter(|_| self.focused);
        let reported = match (surface, self.reported) {
            (Some(surface), _) => ReportedFocus::On(surface),
            (None, ReportedFocus::NotYet) => ReportedFocus::NotYet,
            (None, ReportedFocus::On(_) | ReportedFocus::Off) => ReportedFocus::Off,
        };
        if reported == self.reported {
            return Vec::new();
        }
        self.reported = reported;
        let mut outputs = Vec::new();
        if reported == ReportedFocus::Off {
            self.held.clear();
            outputs.extend(self.change_modifiers(InputModifiers::default()));
        }
        outputs.push(view(DeviceEvent::KeyboardFocus {
            keyboard: self.keyboard,
            surface,
        }));
        outputs
    }

    pub(super) fn report(
        &mut self,
        key: TranslatedKey,
        phase: KeyPhase,
        serials: &mut InputSerials,
    ) -> Result<Vec<HostOutput>, IdsExhausted> {
        let TranslatedKey {
            code,
            stroke,
            modifiers,
            keyup,
        } = key;
        let action = match phase {
            KeyPhase::Repeated if self.held.contains_key(&code) => Some(KeyAction::Repeated),
            KeyPhase::Pressed | KeyPhase::Repeated => {
                let held = HeldKey {
                    stroke: stroke.clone(),
                    keyup,
                };
                self.held.extend([(code, held)]);
                Some(KeyAction::Pressed(serials.issue()?))
            }
            KeyPhase::Released => (self.held.remove(&code)).map(|_| KeyAction::Released),
        };
        let mut outputs: Vec<HostOutput> = self.change_modifiers(modifiers).into_iter().collect();
        outputs.extend(action.map(|action| self.key_event(code, stroke, action)));
        if phase == KeyPhase::Released && keyup == Keyup::EndsLostKeyups {
            outputs.extend(self.release_lost_keyups());
        }
        Ok(outputs)
    }

    fn release_lost_keyups(&mut self) -> Vec<HostOutput> {
        let lost: Vec<(u32, HeldKey)> = (self.held)
            .extract_if(.., |_, held| held.keyup == Keyup::LostWhileMetaHeld)
            .collect();
        (lost.into_iter())
            .map(|(code, held)| self.key_event(code, held.stroke, KeyAction::Released))
            .collect()
    }

    fn key_event(&self, code: u32, stroke: KeyStroke, action: KeyAction) -> HostOutput {
        view(DeviceEvent::Key {
            keyboard: self.keyboard,
            code,
            stroke,
            action,
        })
    }

    fn change_modifiers(&mut self, modifiers: InputModifiers) -> Option<HostOutput> {
        (modifiers != self.modifiers).then(|| {
            self.modifiers = modifiers;
            view(DeviceEvent::Modifiers {
                keyboard: self.keyboard,
                modifiers,
            })
        })
    }
}
