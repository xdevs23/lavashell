// SPDX-License-Identifier: GPL-3.0-only

use crate::{GuestRead, HostMessage};

pub trait StreamDirection {
    const MOST_ATTACHMENTS_PER_FRAME: usize;
}

pub enum GuestToHost {}

impl StreamDirection for GuestToHost {
    const MOST_ATTACHMENTS_PER_FRAME: usize = GuestRead::MOST_ATTACHMENTS;
}

pub enum HostToGuest {}

impl StreamDirection for HostToGuest {
    const MOST_ATTACHMENTS_PER_FRAME: usize = HostMessage::MOST_ATTACHMENTS;
}
