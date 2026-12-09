// SPDX-License-Identifier: GPL-3.0-only
use lavashell_actor::{Merge, MergeEffect};

#[cfg_attr(unix, path = "watch/descriptor.rs")]
#[cfg_attr(not(unix), path = "watch/unwatchable.rs")]
mod source;

pub use source::WatchSource;

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct WatchId(pub u64);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Readiness {
    Readable,
    Writable,
}

#[derive(Debug)]
pub enum WatchRequest {
    Watch(WatchId, WatchSource, Readiness),
    Resume(WatchId),
    Unwatch(WatchId),
}

impl Merge for WatchRequest {
    type Key = ();

    fn effect(&self) -> MergeEffect<()> {
        MergeEffect::Appends
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WatchEvent {
    Ready(WatchId),
}

impl Merge for WatchEvent {
    type Key = WatchId;

    fn effect(&self) -> MergeEffect<WatchId> {
        match *self {
            Self::Ready(watch) => MergeEffect::Overwrites(watch),
        }
    }
}
