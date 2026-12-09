// SPDX-License-Identifier: GPL-3.0-only
#![forbid(unsafe_code)]
use crate::WatchSource;
use std::fmt;
use std::fs::File;
use std::io::{self, PipeReader, PipeWriter, Read, Write};
use std::os::fd::{AsFd, BorrowedFd, OwnedFd};

pub struct TransferReadEnd(File);

pub struct TransferWriteEnd(File);

macro_rules! descriptor_end {
    ($end:ident) => {
        impl From<OwnedFd> for $end {
            fn from(descriptor: OwnedFd) -> Self {
                Self(File::from(descriptor))
            }
        }

        impl From<$end> for OwnedFd {
            fn from(end: $end) -> Self {
                Self::from(end.0)
            }
        }

        impl $end {
            pub fn watch_source(&self) -> io::Result<WatchSource> {
                self.0.as_fd().try_clone_to_owned()
            }
        }

        impl AsFd for $end {
            fn as_fd(&self) -> BorrowedFd<'_> {
                self.0.as_fd()
            }
        }

        impl fmt::Debug for $end {
            fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
                formatter
                    .debug_tuple(stringify!($end))
                    .field(&self.as_fd())
                    .finish()
            }
        }
    };
}

descriptor_end!(TransferReadEnd);
descriptor_end!(TransferWriteEnd);

impl From<PipeReader> for TransferReadEnd {
    fn from(reader: PipeReader) -> Self {
        Self::from(OwnedFd::from(reader))
    }
}

impl From<PipeWriter> for TransferWriteEnd {
    fn from(writer: PipeWriter) -> Self {
        Self::from(OwnedFd::from(writer))
    }
}

impl Read for TransferReadEnd {
    fn read(&mut self, buffer: &mut [u8]) -> io::Result<usize> {
        self.0.read(buffer)
    }
}

impl Write for TransferWriteEnd {
    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        self.0.write(bytes)
    }

    fn flush(&mut self) -> io::Result<()> {
        self.0.flush()
    }
}
