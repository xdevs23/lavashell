// SPDX-License-Identifier: GPL-3.0-only
use super::{Motion, MotionEvent};
use crate::host::AospError;
use lavashell_core::id_counter::IdCounter;
use lavashell_platform::OutputId;
use std::collections::BTreeMap;
use std::collections::btree_map::Entry;

#[derive(Default)]
pub(crate) struct TouchSeats {
    assigned: BTreeMap<OutputId, BTreeMap<i64, i64>>,
    ids: IdCounter,
}

impl TouchSeats {
    pub(crate) fn assign(
        &mut self,
        output: OutputId,
        MotionEvent(motion): MotionEvent,
    ) -> Result<MotionEvent, AospError> {
        Ok(MotionEvent(match motion {
            Motion::Touch { seat, action } => Motion::Touch {
                seat: self.seat_on(output, seat)?,
                action,
            },
            mouse @ Motion::Mouse(_) => mouse,
        }))
    }

    pub(crate) fn forget(&mut self, output: OutputId) {
        let _seats_of_a_screen_reported_before = self.assigned.remove(&output);
    }

    fn seat_on(&mut self, output: OutputId, seat: i64) -> Result<i64, AospError> {
        match self.assigned.entry(output).or_default().entry(seat) {
            Entry::Occupied(assigned) => Ok(*assigned.get()),
            Entry::Vacant(unassigned) => {
                let id = self.ids.next_id().map_err(AospError::NumberTouchSeat)?;
                let assigned = i64::try_from(id).map_err(AospError::TouchSeatBeyondTouchIds)?;
                Ok(*unassigned.insert(assigned))
            }
        }
    }
}
