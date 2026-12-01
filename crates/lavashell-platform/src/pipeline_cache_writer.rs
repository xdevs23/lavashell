// SPDX-License-Identifier: GPL-3.0-only
use crate::{PipelineCacheFile, PipelineCacheFileError};
use lavashell_actor::{
    Actor, Closed, Flow, Handle, JoinError, Merge, MergeEffect, Sender, SpawnError, mailbox, spawn,
};
use std::convert::Infallible;
#[cfg(any(test, feature = "test-support"))]
use std::sync::mpsc::{self, SyncSender};

type FailedWriteReport = Box<dyn FnMut(PipelineCacheFileError) + Send>;

#[derive(Clone, Copy, Debug, PartialEq, Eq, thiserror::Error)]
#[error("the thread that writes the pipeline cache has stopped")]
pub struct PipelineCacheWriterStopped;

impl From<Closed> for PipelineCacheWriterStopped {
    fn from(Closed: Closed) -> Self {
        Self
    }
}

pub struct PipelineCacheWriter {
    writes: Sender<PipelineCacheWrite>,
    actor: Option<Handle<PipelineCachePersister>>,
}

enum PipelineCacheWrite {
    Replace(Vec<u8>),
    #[cfg(any(test, feature = "test-support"))]
    ReportWhenWritten(SyncSender<()>),
    Stop {
        last: Option<Vec<u8>>,
    },
}

#[derive(PartialEq, Eq, Hash)]
struct LatestPipelineCache;

impl Merge for PipelineCacheWrite {
    type Key = LatestPipelineCache;

    fn effect(&self) -> MergeEffect<LatestPipelineCache> {
        match self {
            Self::Replace(_) => MergeEffect::Overwrites(LatestPipelineCache),
            #[cfg(any(test, feature = "test-support"))]
            Self::ReportWhenWritten(_) => MergeEffect::Appends,
            Self::Stop { .. } => MergeEffect::Appends,
        }
    }
}

struct PipelineCachePersister {
    file: PipelineCacheFile,
    on_disk: Option<Vec<u8>>,
    unwritten: Option<Vec<u8>>,
    report_failed_write: FailedWriteReport,
}

impl PipelineCachePersister {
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

impl Actor for PipelineCachePersister {
    type Input = PipelineCacheWrite;
    type Error = Infallible;

    fn handle(&mut self, write: PipelineCacheWrite) -> Result<Flow, Infallible> {
        match write {
            PipelineCacheWrite::Replace(bytes) => self.persist(bytes),
            #[cfg(any(test, feature = "test-support"))]
            PipelineCacheWrite::ReportWhenWritten(written) => {
                let _waiter_gone_needs_no_report = written.send(());
            }
            PipelineCacheWrite::Stop { last } => {
                if let Some(bytes) = last.or_else(|| self.unwritten.take()) {
                    self.persist(bytes);
                }
                return Ok(Flow::Stop);
            }
        }
        Ok(Flow::Continue)
    }
}

impl PipelineCacheWriter {
    pub fn start(
        file: PipelineCacheFile,
        on_disk: Option<Vec<u8>>,
        report_failed_write: impl FnMut(PipelineCacheFileError) + Send + 'static,
    ) -> Result<Self, SpawnError<Infallible>> {
        let (writes, inbox) = mailbox();
        let report_failed_write: FailedWriteReport = Box::new(report_failed_write);
        let actor = spawn("pipeline cache writer", inbox, move || {
            Ok(PipelineCachePersister {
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

    pub fn replace(&self, bytes: Vec<u8>) -> Result<(), PipelineCacheWriterStopped> {
        Ok(self.writes.push(PipelineCacheWrite::Replace(bytes))?)
    }

    #[cfg(any(test, feature = "test-support"))]
    pub fn wait_until_written(&self) -> Result<(), PipelineCacheWriterStopped> {
        let (written, report) = mpsc::sync_channel(1);
        self.writes
            .push(PipelineCacheWrite::ReportWhenWritten(written))?;
        report
            .recv()
            .map_err(|mpsc::RecvError| PipelineCacheWriterStopped)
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
        let _stopped_writer_needs_no_stop = self.writes.push(PipelineCacheWrite::Stop { last });
        actor.join()
    }
}

impl Drop for PipelineCacheWriter {
    fn drop(&mut self) {
        let _panicked_writer_left_the_file_as_it_was = self.stop();
    }
}

#[cfg(test)]
mod tests;
