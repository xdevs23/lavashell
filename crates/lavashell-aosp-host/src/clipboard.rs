// SPDX-License-Identifier: GPL-3.0-only
#![forbid(unsafe_code)]
use crate::clip::{ClipOffer, ClipReader};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ClipSet {
    Set,
    Refused,
}

pub trait ClipboardAccess: ClipReader {
    fn read_offer(&self) -> Option<ClipOffer>;

    fn set_text(&self, text: &str) -> ClipSet;
}
