// SPDX-License-Identifier: GPL-3.0-only
use crate::{CacheFile, CacheFileError};
use lavashell_actor::{
    Actor, Closed, Flow, Handle, JoinError, Merge, MergeEffect, Sender, SpawnError, mailbox, spawn,
};
use std::convert::Infallible;
#[cfg(any(test, feature = "test-support"))]
use std::sync::mpsc::{self, SyncSender};

type FailedWriteReport = Box<dyn FnMut(CacheFileError) + Send>;

#[derive(Clone, Copy, Debug, PartialEq, Eq, thiserror::Error)]
#[error("the thread that writes the cache file has stopped")]
pub struct CacheFileWriterStopped;

impl From<Closed> for CacheFileWriterStopped {
    fn from(Closed: Closed) -> Self {
        Self
    }
}

pub struct CacheFileWriter {
    writes: Sender<CacheFileWrite>,
    actor: Option<Handle<CacheFilePersister>>,
}

enum CacheFileWrite {
    Replace(Vec<u8>),
    #[cfg(any(test, feature = "test-support"))]
    ReportWhenWritten(SyncSender<()>),
    Stop {
        last: Option<Vec<u8>>,
    },
}

#[derive(PartialEq, Eq, Hash)]
struct LatestCacheFileBody;

impl Merge for CacheFileWrite {
    type Key = LatestCacheFileBody;

    fn effect(&self) -> MergeEffect<LatestCacheFileBody> {
        match self {
            Self::Replace(_) => MergeEffect::Overwrites(LatestCacheFileBody),
            #[cfg(any(test, feature = "test-support"))]
            Self::ReportWhenWritten(_) => MergeEffect::Appends,
            Self::Stop { .. } => MergeEffect::Appends,
        }
    }
}

struct CacheFilePersister {
    file: CacheFile,
    on_disk: Option<Vec<u8>>,
    unwritten: Option<Vec<u8>>,
    report_failed_write: FailedWriteReport,
}

impl CacheFilePersister {
    fn persist(&mut self, bytes: Vec<u8>) {
        if self.on_disk.as_ref() == Some(&bytes) {
            self.unwritten = None;
            return;
        }
        match self.file.replace(&bytes) {
            Ok(()) => {
                self.on_disk = Some(bytes);
                self.unwritten = None;
            }
            Err(failure) => {
                self.unwritten = Some(bytes);
                (self.report_failed_write)(failure);
            }
        }
    }
}

impl Actor for CacheFilePersister {
    type Input = CacheFileWrite;
    type Error = Infallible;

    fn handle(&mut self, write: CacheFileWrite) -> Result<Flow, Infallible> {
        match write {
            CacheFileWrite::Replace(bytes) => self.persist(bytes),
            #[cfg(any(test, feature = "test-support"))]
            CacheFileWrite::ReportWhenWritten(written) => {
                let _waiter_gone_needs_no_report = written.send(());
            }
            CacheFileWrite::Stop { last } => {
                if let Some(bytes) = last.or_else(|| self.unwritten.take()) {
                    self.persist(bytes);
                }
                return Ok(Flow::Stop);
            }
        }
        Ok(Flow::Continue)
    }
}

impl CacheFileWriter {
    pub fn start(
        file: CacheFile,
        on_disk: Option<Vec<u8>>,
        report_failed_write: impl FnMut(CacheFileError) + Send + 'static,
    ) -> Result<Self, SpawnError<Infallible>> {
        let (writes, inbox) = mailbox();
        let report_failed_write: FailedWriteReport = Box::new(report_failed_write);
        let actor = spawn("cache file writer", inbox, move || {
            Ok(CacheFilePersister {
                file,
                on_disk,
                unwritten: None,
                report_failed_write,
            })
        })?;
        Ok(Self {
            writes,
            actor: Some(actor),
        })
    }

    pub fn replace(&self, bytes: Vec<u8>) -> Result<(), CacheFileWriterStopped> {
        Ok(self.writes.push(CacheFileWrite::Replace(bytes))?)
    }

    #[cfg(any(test, feature = "test-support"))]
    pub fn wait_until_written(&self) -> Result<(), CacheFileWriterStopped> {
        let (written, report) = mpsc::sync_channel(1);
        self.writes
            .push(CacheFileWrite::ReportWhenWritten(written))?;
        report
            .recv()
            .map_err(|mpsc::RecvError| CacheFileWriterStopped)
    }

    pub fn stop(&mut self) -> Result<(), JoinError<Infallible>> {
        self.stop_after(None)
    }

    pub fn replace_and_stop(&mut self, bytes: Vec<u8>) -> Result<(), JoinError<Infallible>> {
        self.stop_after(Some(bytes))
    }

    fn stop_after(&mut self, last: Option<Vec<u8>>) -> Result<(), JoinError<Infallible>> {
        let Some(actor) = self.actor.take() else {
            return Ok(());
        };
        let _stopped_writer_needs_no_stop = self.writes.push(CacheFileWrite::Stop { last });
        actor.join()
    }
}

impl Drop for CacheFileWriter {
    fn drop(&mut self) {
        let _panicked_writer_left_the_file_as_it_was = self.stop();
    }
}

#[cfg(test)]
mod tests;
