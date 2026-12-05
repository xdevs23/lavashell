// SPDX-License-Identifier: GPL-3.0-only
use lavashell_core::platform::LayoutDirection;

#[derive(Clone, Copy, Debug)]
pub struct LayoutDirectionReading {
    pub direction: i32,
    pub left_to_right: i32,
    pub right_to_left: i32,
}

impl LayoutDirectionReading {
    pub(crate) fn layout_direction(self) -> Option<LayoutDirection> {
        match self.direction {
            direction if direction == self.left_to_right => Some(LayoutDirection::LeftToRight),
            direction if direction == self.right_to_left => Some(LayoutDirection::RightToLeft),
            _ => None,
        }
    }
}
