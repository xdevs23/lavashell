// SPDX-License-Identifier: GPL-3.0-only

const SHOWN_FRAMES_PROVING_A_HEALTHY_DEVICE: u64 = 60;

#[derive(Default)]
pub(super) struct DeviceReplacements {
    shown_on_the_current_device: u64,
    shown_frames_the_replacement_must_exceed: Option<u64>,
}

#[derive(Clone, Copy, Debug)]
pub(super) struct DeviceNotReplaceable {
    pub(super) shown_on_the_lost_device: u64,
    pub(super) shown_frames_it_had_to_exceed: u64,
}

impl DeviceReplacements {
    pub(super) fn count_shown_frame(&mut self) {
        self.shown_on_the_current_device = self.shown_on_the_current_device.saturating_add(1);
        if (self.shown_frames_the_replacement_must_exceed)
            .is_some_and(|required| self.shown_on_the_current_device > required)
        {
            self.shown_frames_the_replacement_must_exceed = None;
        }
    }

    pub(super) const fn may_replace(&self) -> Result<(), DeviceNotReplaceable> {
        match self.shown_frames_the_replacement_must_exceed {
            None => Ok(()),
            Some(shown_frames_it_had_to_exceed) => Err(DeviceNotReplaceable {
                shown_on_the_lost_device: self.shown_on_the_current_device,
                shown_frames_it_had_to_exceed,
            }),
        }
    }

    pub(super) fn record_replacement(&mut self) {
        let required =
            (self.shown_on_the_current_device).min(SHOWN_FRAMES_PROVING_A_HEALTHY_DEVICE);
        self.shown_frames_the_replacement_must_exceed = Some(required);
        self.shown_on_the_current_device = 0;
    }
}

#[cfg(test)]
mod tests;
