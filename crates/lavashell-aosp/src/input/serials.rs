// SPDX-License-Identifier: GPL-3.0-only
use lavashell_core::id_counter::{IdCounter, IdsExhausted};
use lavashell_platform::InputSerial;

#[derive(Default)]
pub(crate) struct InputSerials(IdCounter);

impl InputSerials {
    pub(crate) fn issue(&mut self) -> Result<InputSerial, IdsExhausted> {
        self.0.next_id().map(InputSerial)
    }
}
