// SPDX-License-Identifier: GPL-3.0-only

use crate::Fields;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Frame<'frame> {
    Head(Fields<'frame>),
    Element(Fields<'frame>),
    End,
}
