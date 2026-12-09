// SPDX-License-Identifier: GPL-3.0-only

use lavashell_core::view::{InputAnswer, InputEvent};
use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub struct InputSequence(pub u64);

#[derive(Debug, PartialEq, Serialize, Deserialize)]
pub struct ForwardedInput {
    pub sequence: InputSequence,
    pub event: InputEvent,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct InputVerdict {
    pub sequence: InputSequence,
    pub outcome: InputAnswer,
}
