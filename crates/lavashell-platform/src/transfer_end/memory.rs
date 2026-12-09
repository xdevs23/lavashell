// SPDX-License-Identifier: GPL-3.0-only
#![forbid(unsafe_code)]
use std::collections::VecDeque;
use std::fmt;
use std::io::{self, Read, Write};
use std::mem;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

type ReadyWaiter = Box<dyn FnOnce() + Send>;

#[derive(Default)]
struct PipeState {
    bytes: VecDeque<u8>,
    reader_gone: bool,
    writer_gone: bool,
    waiting_reader: Option<ReadyWaiter>,
}

type Pipe = Arc<Mutex<PipeState>>;

pub struct TransferReadEnd(Pipe);

pub struct TransferWriteEnd(Pipe);

pub struct WatchSource {
    pipe: Pipe,
    end: PipeEnd,
}

#[derive(Clone, Copy, Debug)]
enum PipeEnd {
    Read,
    Write,
}

#[must_use]
pub fn open_transfer_pipe() -> (TransferReadEnd, TransferWriteEnd) {
    let pipe = Pipe::default();
    (TransferReadEnd(Arc::clone(&pipe)), TransferWriteEnd(pipe))
}

fn lock(pipe: &Pipe) -> MutexGuard<'_, PipeState> {
    pipe.lock().unwrap_or_else(PoisonError::into_inner)
}

fn wake_reader(mut state: MutexGuard<'_, PipeState>) {
    let waiting = state.waiting_reader.take();
    drop(state);
    if let Some(wake) = waiting {
        wake();
    }
}

impl PipeState {
    fn readable(&self) -> bool {
        !self.bytes.is_empty() || self.writer_gone
    }
}

impl TransferReadEnd {
    pub fn watch_source(&self) -> io::Result<WatchSource> {
        Ok(WatchSource {
            pipe: Arc::clone(&self.0),
            end: PipeEnd::Read,
        })
    }
}

impl TransferWriteEnd {
    pub fn watch_source(&self) -> io::Result<WatchSource> {
        Ok(WatchSource {
            pipe: Arc::clone(&self.0),
            end: PipeEnd::Write,
        })
    }
}

impl WatchSource {
    pub fn wake_when_ready(&self, wake: impl FnOnce() + Send + 'static) {
        let mut state = lock(&self.pipe);
        match self.end {
            PipeEnd::Read if !state.readable() => state.waiting_reader = Some(Box::new(wake)),
            PipeEnd::Read | PipeEnd::Write => {
                drop(state);
                wake();
            }
        }
    }
}

impl Drop for WatchSource {
    fn drop(&mut self) {
        if let PipeEnd::Read = self.end {
            let unwatched = lock(&self.pipe).waiting_reader.take();
            drop(unwatched);
        }
    }
}

impl Read for TransferReadEnd {
    fn read(&mut self, buffer: &mut [u8]) -> io::Result<usize> {
        let mut state = lock(&self.0);
        if !state.readable() {
            return Err(io::ErrorKind::WouldBlock.into());
        }
        state.bytes.read(buffer)
    }
}

impl Write for TransferWriteEnd {
    fn write(&mut self, written: &[u8]) -> io::Result<usize> {
        let mut state = lock(&self.0);
        if state.reader_gone {
            return Err(io::ErrorKind::BrokenPipe.into());
        }
        (state.bytes.try_reserve(written.len()))
            .map_err(|error| io::Error::new(io::ErrorKind::OutOfMemory, error))?;
        state.bytes.extend(written);
        wake_reader(state);
        Ok(written.len())
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

impl Drop for TransferReadEnd {
    fn drop(&mut self) {
        let mut state = lock(&self.0);
        state.reader_gone = true;
        let unread = mem::take(&mut state.bytes);
        drop(state);
        drop(unread);
    }
}

impl Drop for TransferWriteEnd {
    fn drop(&mut self) {
        let mut state = lock(&self.0);
        state.writer_gone = true;
        wake_reader(state);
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

impl fmt::Debug for WatchSource {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("WatchSource")
            .field("end", &self.end)
            .finish_non_exhaustive()
    }
}

#[cfg(test)]
mod tests;
