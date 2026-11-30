// SPDX-License-Identifier: GPL-3.0-only
use crate::Error;
use lavashell_renderer::{CompletionStatus, FailureList};
use lavashell_vulkan::{Commands, Device, Status, Submission, Submitted};
use std::sync::Arc;

pub struct Completion(Pending);

enum Pending {
    Signal(Submission),
    Commands(Submitted),
}

impl Completion {
    pub(super) fn after_submitted(device: &Arc<Device>) -> Result<Self, Error> {
        (device.signal())
            .map(|signal| Self(Pending::Signal(signal)))
            .map_err(Error::SubmitCompletion)
    }

    pub(super) fn of_commands(submitted: Submitted) -> Self {
        Self(Pending::Commands(submitted))
    }

    pub(super) fn reclaim(self) -> Result<Option<Commands>, Error> {
        match self.0 {
            Pending::Signal(_) => Ok(None),
            Pending::Commands(submitted) => (submitted.reclaim())
                .map(Some)
                .map_err(Error::CompletionStatus),
        }
    }

    pub fn status(&self) -> Result<CompletionStatus, Error> {
        let status = match &self.0 {
            Pending::Signal(submission) => submission.status(),
            Pending::Commands(submitted) => submitted.status(),
        };
        match status.map_err(Error::CompletionStatus)? {
            Status::Pending => Ok(CompletionStatus::Pending),
            Status::Complete => Ok(CompletionStatus::Complete),
        }
    }
}

pub(super) fn finish_completed<T>(
    entries: &mut Vec<T>,
    completion: impl Fn(&T) -> &Completion,
    mut finish: impl FnMut(T),
) -> Result<(), Error> {
    let mut failures = FailureList::default();
    for entry in std::mem::take(entries) {
        match completion(&entry).status() {
            Ok(CompletionStatus::Complete) => finish(entry),
            Ok(CompletionStatus::Pending) => entries.push(entry),
            Err(error) => {
                failures.push(error);
                entries.push(entry);
            }
        }
    }
    failures.into_result()
}
