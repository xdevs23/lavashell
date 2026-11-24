// SPDX-License-Identifier: GPL-3.0-only
use super::View;
use crate::preferences::MOTION;
use crate::reactive::Phase;

impl View {
    pub(super) fn follow_motion_preference(&mut self) {
        if self.motion_scope.is_dirty() {
            let preference = self.root_values.value(&MOTION);
            let preference = self
                .motion_scope
                .track(Phase::Composition, || preference.get());
            self.motion.set_preference(preference);
        }
    }
}
