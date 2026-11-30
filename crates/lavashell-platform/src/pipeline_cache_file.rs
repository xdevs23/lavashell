// SPDX-License-Identifier: GPL-3.0-only
use lavashell_error_chain::next_step::{NamesNextStep, NextStep};
use std::ffi::OsString;
use std::fs::{self, File};
use std::io::{self, Write};
use std::path::{Path, PathBuf};

const APPLICATION_DIRECTORY: &str = "lavashell";
const FILE_NAME: &str = "pipeline-cache";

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
        let partial = (self.directory).join(format!("{FILE_NAME}.{}.partial", std::process::id()));
        let path = self.path();
        let written = self.write_through(&partial, &path, bytes);
        if written.is_err() {
            let _partial_file_stays_when_it_cannot_be_removed = fs::remove_file(&partial);
        }
        written.map_err(|source| PipelineCacheFileError::Write { path, source })
    }

    fn write_through(&self, partial: &Path, path: &Path, bytes: &[u8]) -> io::Result<()> {
        fs::create_dir_all(&self.directory)?;
        let mut file = File::create(partial)?;
        file.write_all(bytes)?;
        file.sync_all()?;
        fs::rename(partial, path)
    }
}

// https://specifications.freedesktop.org/basedir-spec/latest/#variables
fn user_cache_directory(cache_home: Option<OsString>, home: Option<OsString>) -> Option<PathBuf> {
    let absolute = |value: OsString| Some(PathBuf::from(value)).filter(|path| path.is_absolute());
    (cache_home.and_then(absolute))
        .or_else(|| home.and_then(absolute).map(|home| home.join(".cache")))
}

#[cfg(test)]
mod tests;
