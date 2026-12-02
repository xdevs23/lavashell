// SPDX-License-Identifier: GPL-3.0-only
use lavashell_core::view::Cursor;
use lavashell_platform::{InputRequest, PointerDevice};
use std::collections::BTreeMap;

#[derive(Default)]
pub(crate) struct ShownCursors {
    requested: BTreeMap<PointerDevice, Cursor>,
}

impl ShownCursors {
    pub fn show(&mut self, pointer: PointerDevice, cursor: Cursor) -> InputRequest {
        let _cursor_requested_before = self.requested.insert(pointer, cursor);
        InputRequest::SetCursor(pointer, cursor)
    }

    pub fn show_changed(&mut self, pointer: PointerDevice, cursor: Cursor) -> Option<InputRequest> {
        (self.requested.get(&pointer) != Some(&cursor)).then(|| self.show(pointer, cursor))
    }

    pub fn forget(&mut self, pointer: PointerDevice) {
        let _cursor_of_a_pointer_gone = self.requested.remove(&pointer);
    }
}
