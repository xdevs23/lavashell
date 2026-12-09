// SPDX-License-Identifier: GPL-3.0-only
use super::InputSerial;
use lavashell_ids::{IdCounter, IdsExhausted};

#[derive(Default)]
pub struct InputSerials(IdCounter);

impl InputSerials {
    pub fn issue(&mut self) -> Result<InputSerial, IdsExhausted> {
        self.0.next_id().map(InputSerial)
    }
}
