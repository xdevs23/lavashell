// SPDX-License-Identifier: GPL-3.0-only
use envelope::{EnvelopeHeader, EnvelopeReadFailure, read_verified_body};
use lavashell_error_chain::next_step::{NamesNextStep, NextStep};
use std::ffi::OsString;
use std::fs::{self, File, OpenOptions};
use std::io::{self, BufReader, BufWriter, IntoInnerError, Write};
use std::iter;
use std::num::TryFromIntError;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

pub use envelope::CacheFileDefect;

mod envelope;

const APPLICATION_DIRECTORY: &str = "lavashell";

static PARTIAL_FILES_NAMED: AtomicU64 = AtomicU64::new(0);

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CacheDirectory {
    directory: PathBuf,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CacheFileName {
    PipelineCache,
    ShaderCalibration,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CacheFile {
    directory: PathBuf,
    name: CacheFileName,
}

#[derive(Debug, thiserror::Error)]
pub enum CacheFileError {
    #[error("cannot read the cache file at {path:?}")]
    Read {
        path: PathBuf,
        #[source]
        source: io::Error,
    },
    #[error("the cache file at {path:?} is corrupted")]
    Corrupted {
        path: PathBuf,
        #[source]
        defect: CacheFileDefect,
    },
    #[error("the cache file for {path:?} is too large to record its length")]
    Oversized {
        path: PathBuf,
        #[source]
        source: TryFromIntError,
    },
    #[error("this process has named every partial cache file it can in {directory:?}")]
    PartialNamesExhausted { directory: PathBuf },
    #[error("cannot write the cache file at {path:?}")]
    Write {
        path: PathBuf,
        #[source]
        source: io::Error,
    },
}

impl NamesNextStep for CacheFileError {
    fn next_step(&self) -> NextStep {
        match self {
            Self::Read { .. } | Self::Write { .. } => NextStep::RepairTheCacheDirectory,
            Self::Corrupted { .. } => NextStep::LetTheAppRebuildTheCache,
            Self::Oversized { .. } | Self::PartialNamesExhausted { .. } => {
                NextStep::ReportTheFailure
            }
        }
    }
}

impl CacheDirectory {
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
    pub fn file(&self, name: CacheFileName) -> CacheFile {
        CacheFile {
            directory: self.directory.clone(),
            name,
        }
    }
}

impl CacheFileName {
    const fn file_name(self) -> &'static str {
        match self {
            Self::PipelineCache => "pipeline-cache",
            Self::ShaderCalibration => "shader-calibration",
        }
    }
}

impl CacheFile {
    #[must_use]
    pub fn path(&self) -> PathBuf {
        self.directory.join(self.name.file_name())
    }

    pub fn read(&self) -> Result<Option<Vec<u8>>, CacheFileError> {
        let path = self.path();
        let file = match File::open(&path) {
            Ok(file) => file,
            Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(None),
            Err(source) => return Err(CacheFileError::Read { path, source }),
        };
        match read_verified_body(&mut BufReader::new(file)) {
            Ok(body) => Ok(Some(body)),
            Err(EnvelopeReadFailure::Io(source)) => Err(CacheFileError::Read { path, source }),
            Err(EnvelopeReadFailure::Defect(defect)) => {
                Err(CacheFileError::Corrupted { path, defect })
            }
        }
    }

    pub fn replace(&self, body: &[u8]) -> Result<(), CacheFileError> {
        let path = self.path();
        let header =
            EnvelopeHeader::describing(body).map_err(|source| CacheFileError::Oversized {
                path: path.clone(),
                source,
            })?;
        let write_failed = |source| CacheFileError::Write {
            path: path.clone(),
            source,
        };
        fs::create_dir_all(&self.directory).map_err(write_failed)?;
        let partial = create_unclaimed_partial(self.partial_names())
            .map_err(write_failed)?
            .ok_or_else(|| CacheFileError::PartialNamesExhausted {
                directory: self.directory.clone(),
            })?;
        let written = write_through(partial.file, &partial.path, &path, &header, body);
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
        .map(move |number| {
            let name = self.name.file_name();
            (self.directory).join(format!("{name}.{process}.{number}.partial"))
        })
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

fn write_through(
    file: File,
    partial: &Path,
    path: &Path,
    header: &EnvelopeHeader,
    body: &[u8],
) -> io::Result<()> {
    let mut writer = BufWriter::new(file);
    header.write_to(&mut writer)?;
    writer.write_all(body)?;
    let file = writer.into_inner().map_err(IntoInnerError::into_error)?;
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
