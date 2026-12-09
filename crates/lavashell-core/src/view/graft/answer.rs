// SPDX-License-Identifier: GPL-3.0-only
use super::reply::ToHost;
use crate::view::{InputEvent, View};
use lavashell_enum_values::enum_with_values;

enum_with_values! {
    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    #[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
    pub enum InputAnswer {
        Handled,
        Unhandled,
    }

    pub const ALL;
}

impl View {
    pub fn answer_input(&mut self, input: InputEvent) -> InputAnswer {
        let mut reply = ToHost::answering();
        self.handle(input, None, &mut reply);
        self.finish_handling();
        reply.answer()
    }
}
