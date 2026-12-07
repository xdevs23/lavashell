// SPDX-License-Identifier: GPL-3.0-only

use lavashell_core::view::InputEvent;
use lavashell_enum_values::enum_with_values;
use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub struct InputSequence(pub u64);

#[derive(Debug, PartialEq, Serialize, Deserialize)]
pub struct ForwardedInput {
    pub sequence: InputSequence,
    pub event: InputEvent,
}

enum_with_values! {
    #[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
    pub enum InputOutcome {
        Handled,
        Unhandled,
    }

    pub const ALL;
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct InputVerdict {
    pub sequence: InputSequence,
    pub outcome: InputOutcome,
}
