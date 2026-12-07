// SPDX-License-Identifier: GPL-3.0-only
use crate::emulated_device::OnlineDevice;
use crate::error::{FileOperation, RoundTripError};
use lavashell_error_chain::message_chain;
use std::fmt;
use std::fs::File;
use std::path::{Path, PathBuf};

#[derive(Debug, PartialEq, Eq)]
pub enum DeviceLogDestination {
    BesideOutput(PathBuf),
    KeptTemporary,
}

impl DeviceLogDestination {
    #[must_use]
    pub fn for_probe(output: Option<&Path>, probe: &Result<(), RoundTripError>) -> Option<Self> {
        match (output, probe) {
            (_, Err(failure)) if failure.left_device_unreachable() => None,
            (Some(output), _) => Some(Self::BesideOutput(output.with_extension("logcat"))),
            (None, Err(_)) => Some(Self::KeptTemporary),
            (None, Ok(())) => None,
        }
    }

    pub fn save(&self, device: &OnlineDevice<'_>) -> Result<PathBuf, RoundTripError> {
        match self {
            Self::BesideOutput(path) => {
                let file =
                    File::create(path).map_err(RoundTripError::file(FileOperation::Write, path))?;
                device.write_log(file)?;
                Ok(path.clone())
            }
            Self::KeptTemporary => {
                let staged = tempfile::Builder::new()
                    .prefix("lavashell-device-")
                    .suffix(".logcat")
                    .tempfile()
                    .map_err(RoundTripError::file(
                        FileOperation::CreateTemporary,
                        std::env::temp_dir(),
                    ))?;
                device.write_log(
                    staged
                        .as_file()
                        .try_clone()
                        .map_err(RoundTripError::ShareLog)?,
                )?;
                staged.into_temp_path().keep().map_err(|failure| {
                    RoundTripError::file(FileOperation::KeepLog, &*failure.path)(failure.error)
                })
            }
        }
    }
}

#[derive(Debug)]
pub enum DeviceLogNotice {
    Saved(PathBuf),
    Unsaved(RoundTripError),
}

impl fmt::Display for DeviceLogNotice {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Saved(path) => write!(formatter, "the log of the device is {}", path.display()),
            Self::Unsaved(failure) => formatter.write_str(&message_chain(failure)),
        }
    }
}

#[derive(Debug)]
pub struct ProbeConclusion {
    pub result: Result<(), RoundTripError>,
    pub device_log: Option<DeviceLogNotice>,
}

impl ProbeConclusion {
    #[must_use]
    pub fn new(
        probe: Result<(), RoundTripError>,
        saved_log: Option<Result<PathBuf, RoundTripError>>,
    ) -> Self {
        match (probe, saved_log) {
            (Ok(()), Some(Err(unsaved))) => Self {
                result: Err(unsaved),
                device_log: None,
            },
            (Ok(()), Some(Ok(_)) | None) => Self {
                result: Ok(()),
                device_log: None,
            },
            (Err(failure), saved_log) => Self {
                result: Err(failure),
                device_log: saved_log.map(|saved| {
                    saved.map_or_else(DeviceLogNotice::Unsaved, DeviceLogNotice::Saved)
                }),
            },
        }
    }

    pub fn report(self) -> Result<(), RoundTripError> {
        if let Some(notice) = self.device_log {
            eprintln!("{notice}");
        }
        self.result
    }
}

#[cfg(test)]
mod tests;
