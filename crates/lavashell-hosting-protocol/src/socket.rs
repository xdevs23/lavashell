// SPDX-License-Identifier: GPL-3.0-only

mod input;
mod output;
mod reader;
mod writer;

pub use input::{AncillaryUnreadable, AttachedInput, AttachmentsUnmatched};
pub use output::{AttachedOutput, SendProgress, SocketSendError};
pub use reader::{AttachedRead, SocketReadError, SocketReader};
pub use writer::{SocketWriteError, SocketWriter};

// https://github.com/torvalds/linux/blob/v7.2/include/net/scm.h
const MOST_ATTACHMENTS_PER_SEND: usize = 253;
