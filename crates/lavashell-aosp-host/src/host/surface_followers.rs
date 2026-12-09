// SPDX-License-Identifier: GPL-3.0-only
#![forbid(unsafe_code)]
use super::AospReports;
use super::accessible_tree::ScreenAccessibility;
use super::edited_field::EditedField;
use super::screen_keyboard::ScreenKeyboard;
use crate::native_api::NativeApi;
use lavashell_core::surface::SurfaceId;
use lavashell_platform::OutputId;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum ShownChange {
    Shown(SurfaceId),
    Hidden,
    Dropped,
}

pub(super) trait SurfaceFollower {
    fn follow<P: NativeApi>(&mut self, change: ShownChange, reports: &AospReports<P>);
}

pub(super) struct SurfaceFollowers {
    pub(super) keyboard: ScreenKeyboard,
    pub(super) field: EditedField,
    pub(super) accessibility: ScreenAccessibility,
}

impl SurfaceFollowers {
    pub(super) fn new(output: OutputId) -> Self {
        Self {
            keyboard: ScreenKeyboard::new(output),
            field: EditedField::default(),
            accessibility: ScreenAccessibility::default(),
        }
    }
}

impl SurfaceFollower for SurfaceFollowers {
    fn follow<P: NativeApi>(&mut self, change: ShownChange, reports: &AospReports<P>) {
        self.keyboard.follow(change, reports);
        self.field.follow(change, reports);
        self.accessibility.follow(change, reports);
    }
}
