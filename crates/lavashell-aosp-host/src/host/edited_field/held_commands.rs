// SPDX-License-Identifier: GPL-3.0-only
use lavashell_core::input_method::TextCommand;
use std::mem;

#[derive(Default)]
pub(super) struct HeldCommands {
    depth: u32,
    held: Vec<TextCommand>,
}

impl HeldCommands {
    pub(super) fn begin(&mut self) {
        self.depth = self.depth.saturating_add(1);
    }

    pub(super) fn end(&mut self) -> Option<Vec<TextCommand>> {
        match self.depth {
            0 => None,
            1 => {
                self.depth = 0;
                Some(mem::take(&mut self.held))
            }
            deeper => {
                self.depth = deeper - 1;
                None
            }
        }
    }

    pub(super) fn pass(&mut self, commands: Vec<TextCommand>) -> Option<Vec<TextCommand>> {
        if self.depth == 0 {
            Some(commands)
        } else {
            self.held.extend(commands);
            None
        }
    }

    pub(super) fn is_holding(&self) -> bool {
        self.depth > 0
    }

    pub(super) fn release(&mut self) -> Vec<TextCommand> {
        self.depth = 0;
        mem::take(&mut self.held)
    }

    pub(super) fn forget(&mut self) {
        self.depth = 0;
        self.held.clear();
    }
}
