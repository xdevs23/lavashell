// SPDX-License-Identifier: GPL-3.0-only
use std::collections::TryReserveError;
use std::io::{self, Read, Write};
use std::sync::Arc;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PipeProgress {
    Pending,
    Complete,
}

#[derive(Debug, thiserror::Error)]
pub enum PipeReadError {
    #[error("cannot reserve memory for the bytes arriving in the pipe")]
    Reserve(#[source] TryReserveError),
    #[error("cannot read the pipe")]
    Read(#[source] io::Error),
}

#[derive(Default)]
pub struct PipeReadBuffer {
    buffer: Vec<u8>,
    filled: usize,
}

impl PipeReadBuffer {
    pub fn read_from(&mut self, reader: &mut impl Read) -> Result<PipeProgress, PipeReadError> {
        loop {
            if self.filled == self.buffer.len() {
                let additional = self.buffer.len().max(1);
                (self.buffer.try_reserve(additional)).map_err(PipeReadError::Reserve)?;
                self.buffer.resize(self.buffer.capacity(), 0);
            }
            let free = self.buffer.len() - self.filled;
            match reader.read(&mut self.buffer[self.filled..]) {
                Ok(0) => return Ok(PipeProgress::Complete),
                Ok(count) => {
                    self.filled += count;
                    if count < free {
                        return Ok(PipeProgress::Pending);
                    }
                }
                Err(error) if retried(&error) => return Ok(PipeProgress::Pending),
                Err(error) => return Err(PipeReadError::Read(error)),
            }
        }
    }

    #[must_use]
    pub fn into_bytes(mut self) -> Vec<u8> {
        self.buffer.truncate(self.filled);
        self.buffer
    }
}

pub struct PipeWriteBuffer {
    bytes: Arc<[u8]>,
    written: usize,
}

impl PipeWriteBuffer {
    #[must_use]
    pub fn new(bytes: Arc<[u8]>) -> Self {
        Self { bytes, written: 0 }
    }

    pub fn write_to(&mut self, writer: &mut impl Write) -> Result<PipeProgress, io::Error> {
        if self.written < self.bytes.len() {
            match writer.write(&self.bytes[self.written..]) {
                Ok(0) => return Err(io::ErrorKind::WriteZero.into()),
                Ok(count) => self.written += count,
                Err(error) if retried(&error) => {}
                Err(error) => return Err(error),
            }
        }
        Ok(if self.written == self.bytes.len() {
            PipeProgress::Complete
        } else {
            PipeProgress::Pending
        })
    }
}

fn retried(error: &io::Error) -> bool {
    matches!(
        error.kind(),
        io::ErrorKind::Interrupted | io::ErrorKind::WouldBlock
    )
}

#[cfg(test)]
mod tests;
