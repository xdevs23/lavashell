// SPDX-License-Identifier: GPL-3.0-only
use lavashell_error_chain::next_step::{NamesNextStep, NextStep};
use std::ffi::OsString;
use std::fs::{self, File, OpenOptions};
use std::io::{self, Write};
use std::iter;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

const APPLICATION_DIRECTORY: &str = "lavashell";
const FILE_NAME: &str = "pipeline-cache";

static PARTIAL_FILES_NAMED: AtomicU64 = AtomicU64::new(0);

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PipelineCacheFile {
    directory: PathBuf,
}

#[derive(Debug, thiserror::Error)]
pub enum PipelineCacheFileError {
    #[error("cannot read the pipeline cache at {path:?}")]
    Read {
        path: PathBuf,
        #[source]
        source: io::Error,
    },
    #[error("this process has named every partial pipeline cache file it can in {directory:?}")]
    PartialNamesExhausted { directory: PathBuf },
    #[error("cannot write the pipeline cache at {path:?}")]
    Write {
        path: PathBuf,
        #[source]
        source: io::Error,
    },
}

impl NamesNextStep for PipelineCacheFileError {
    fn next_step(&self) -> NextStep {
        match self {
            Self::Read { .. } | Self::Write { .. } => NextStep::RepairTheCacheDirectory,
            Self::PartialNamesExhausted { .. } => NextStep::ReportTheFailure,
        }
    }
}

impl PipelineCacheFile {
    #[must_use]
    pub const fn in_directory(directory: PathBuf) -> Self {
        Self { directory }
    }

    #[must_use]
    pub fn in_user_cache() -> Option<Self> {
        user_cache_directory(std::env::var_os("XDG_CACHE_HOME"), std::env::var_os("HOME"))
            .map(|cache| Self::in_directory(cache.join(APPLICATION_DIRECTORY)))
    }

    #[must_use]
    pub fn path(&self) -> PathBuf {
        self.directory.join(FILE_NAME)
    }

    pub fn read(&self) -> Result<Option<Vec<u8>>, PipelineCacheFileError> {
        let path = self.path();
        match fs::read(&path) {
            Ok(bytes) => Ok(Some(bytes)),
            Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(None),
            Err(source) => Err(PipelineCacheFileError::Read { path, source }),
        }
    }

    pub fn replace(&self, bytes: &[u8]) -> Result<(), PipelineCacheFileError> {
        let path = self.path();
        let write_failed = |source| PipelineCacheFileError::Write {
            path: path.clone(),
            source,
        };
        fs::create_dir_all(&self.directory).map_err(write_failed)?;
        let partial = create_unclaimed_partial(self.partial_names())
            .map_err(write_failed)?
            .ok_or_else(|| PipelineCacheFileError::PartialNamesExhausted {
                directory: self.directory.clone(),
            })?;
        let written = write_through(partial.file, &partial.path, &path, bytes);
        if written.is_err() {
            let _partial_file_stays_when_it_cannot_be_removed = fs::remove_file(&partial.path);
        }
        written.map_err(write_failed)
    }

    fn partial_names(&self) -> impl Iterator<Item = PathBuf> {
        let process = std::process::id();
        iter::from_fn(|| {
            (PARTIAL_FILES_NAMED.try_update(Ordering::Relaxed, Ordering::Relaxed, |named| {
                named.checked_add(1)
            }))
            .ok()
        })
        .map(move |number| (self.directory).join(format!("{FILE_NAME}.{process}.{number}.partial")))
    }
}

struct PartialFile {
    path: PathBuf,
    file: File,
}

fn create_unclaimed_partial(
    names: impl Iterator<Item = PathBuf>,
) -> io::Result<Option<PartialFile>> {
    for path in names {
        match OpenOptions::new().write(true).create_new(true).open(&path) {
            Ok(file) => return Ok(Some(PartialFile { path, file })),
            Err(error) if error.kind() == io::ErrorKind::AlreadyExists => {}
            Err(error) => return Err(error),
        }
    }
    Ok(None)
}

fn write_through(mut file: File, partial: &Path, path: &Path, bytes: &[u8]) -> io::Result<()> {
    file.write_all(bytes)?;
    file.sync_all()?;
    fs::rename(partial, path)
}

// https://specifications.freedesktop.org/basedir-spec/latest/#variables
fn user_cache_directory(cache_home: Option<OsString>, home: Option<OsString>) -> Option<PathBuf> {
    let absolute = |value: OsString| Some(PathBuf::from(value)).filter(|path| path.is_absolute());
    (cache_home.and_then(absolute))
        .or_else(|| home.and_then(absolute).map(|home| home.join(".cache")))
}

#[cfg(test)]
mod tests;
