// SPDX-License-Identifier: GPL-3.0-only
#![forbid(unsafe_code)]
use super::AospReports;
use super::surface_followers::{ShownChange, SurfaceFollower};
use crate::input::{InputSerials, keyboard_on};
use crate::key_input::KeyInput;
use crate::native_api::NativeApi;
use lavashell_core::surface::SurfaceId;
use lavashell_core::ui::InputModifiers;
use lavashell_ids::IdsExhausted;
use lavashell_platform::{DeviceEvent, KeyboardDevice, OutputId};

#[derive(Clone, Copy, PartialEq, Eq)]
enum ReportedFocus {
    NotYet,
    On(SurfaceId),
    Off,
}

pub(super) struct ScreenKeyboard {
    keyboard: KeyboardDevice,
    focused: bool,
    reported: ReportedFocus,
    modifiers: InputModifiers,
}

impl ScreenKeyboard {
    pub(super) fn new(output: OutputId) -> Self {
        Self {
            keyboard: keyboard_on(output),
            focused: false,
            reported: ReportedFocus::NotYet,
            modifiers: InputModifiers::default(),
        }
    }

    pub(super) fn change_input_focus<P: NativeApi>(
        &mut self,
        focused: bool,
        shown: Option<SurfaceId>,
        reports: &AospReports<P>,
    ) {
        self.focused = focused;
        self.focus_on(shown, reports);
    }

    pub(super) fn report_key<P: NativeApi>(
        &mut self,
        input: KeyInput,
        serials: &mut InputSerials,
        reports: &AospReports<P>,
    ) -> Result<(), IdsExhausted> {
        let ReportedFocus::On(..) = self.reported else {
            return Ok(());
        };
        let KeyInput {
            scan_code,
            stroke,
            phase,
            modifiers,
        } = input;
        let action = phase.action(serials)?;
        self.change_modifiers(modifiers, reports);
        reports.report(DeviceEvent::Key {
            keyboard: self.keyboard,
            code: scan_code,
            stroke,
            action,
        });
        Ok(())
    }

    fn focus_on<P: NativeApi>(&mut self, shown: Option<SurfaceId>, reports: &AospReports<P>) {
        let surface = shown.filter(|_| self.focused);
        let reported = match (surface, self.reported) {
            (Some(surface), _) => ReportedFocus::On(surface),
            (None, ReportedFocus::NotYet) => ReportedFocus::NotYet,
            (None, ReportedFocus::On(_) | ReportedFocus::Off) => ReportedFocus::Off,
        };
        if reported != self.reported {
            if reported == ReportedFocus::Off {
                self.change_modifiers(InputModifiers::default(), reports);
            }
            self.reported = reported;
            reports.report(DeviceEvent::KeyboardFocus {
                keyboard: self.keyboard,
                surface,
            });
        }
    }

    fn change_modifiers<P: NativeApi>(
        &mut self,
        modifiers: InputModifiers,
        reports: &AospReports<P>,
    ) {
        if modifiers != self.modifiers {
            self.modifiers = modifiers;
            reports.report(DeviceEvent::Modifiers {
                keyboard: self.keyboard,
                modifiers,
            });
        }
    }
}

impl SurfaceFollower for ScreenKeyboard {
    fn follow<P: NativeApi>(&mut self, change: ShownChange, reports: &AospReports<P>) {
        match change {
            ShownChange::Shown(surface) => self.focus_on(Some(surface), reports),
            ShownChange::Hidden => self.focus_on(None, reports),
            ShownChange::Dropped => {
                if self.reported != ReportedFocus::NotYet {
                    reports.report(DeviceEvent::KeyboardRemoved(self.keyboard));
                }
                self.reported = ReportedFocus::NotYet;
                self.modifiers = InputModifiers::default();
            }
        }
    }
}
