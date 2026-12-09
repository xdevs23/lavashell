// SPDX-License-Identifier: GPL-3.0-only
#![forbid(unsafe_code)]
use std::os::fd::OwnedFd;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ClipOffer {
    pub text: bool,
    pub stream_types: Vec<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ClipText {
    Text(String),
    Empty,
    Unreadable,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StreamCopy {
    Started,
    NoStream,
}

pub trait ClipReader: Send {
    fn read_text(&self) -> ClipText;

    fn copy_stream(&self, mime_type: &str, into: OwnedFd) -> StreamCopy;
}
