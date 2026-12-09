// SPDX-License-Identifier: GPL-3.0-only
#![forbid(unsafe_code)]
use std::collections::VecDeque;
use std::fmt;
use std::io::{self, Read, Write};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

type Channel = Arc<Mutex<VecDeque<u8>>>;

pub struct TransferReadEnd(Channel);

pub struct TransferWriteEnd(Channel);

#[must_use]
pub fn open_transfer_pipe() -> (TransferReadEnd, TransferWriteEnd) {
    let channel = Channel::default();
    (
        TransferReadEnd(Arc::clone(&channel)),
        TransferWriteEnd(channel),
    )
}

fn lock(channel: &Channel) -> MutexGuard<'_, VecDeque<u8>> {
    channel.lock().unwrap_or_else(PoisonError::into_inner)
}

fn other_end_open(channel: &Channel) -> bool {
    Arc::strong_count(channel) > 1
}

impl Read for TransferReadEnd {
    fn read(&mut self, buffer: &mut [u8]) -> io::Result<usize> {
        let mut bytes = lock(&self.0);
        if bytes.is_empty() && other_end_open(&self.0) {
            return Err(io::ErrorKind::WouldBlock.into());
        }
        bytes.read(buffer)
    }
}

impl Write for TransferWriteEnd {
    fn write(&mut self, written: &[u8]) -> io::Result<usize> {
        let mut bytes = lock(&self.0);
        if !other_end_open(&self.0) {
            return Err(io::ErrorKind::BrokenPipe.into());
        }
        (bytes.try_reserve(written.len()))
            .map_err(|error| io::Error::new(io::ErrorKind::OutOfMemory, error))?;
        bytes.extend(written);
        Ok(written.len())
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

impl fmt::Debug for TransferReadEnd {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("TransferReadEnd")
            .finish_non_exhaustive()
    }
}

impl fmt::Debug for TransferWriteEnd {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("TransferWriteEnd")
            .finish_non_exhaustive()
    }
}

#[cfg(test)]
mod tests;
