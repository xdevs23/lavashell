// SPDX-License-Identifier: GPL-3.0-only
use lavashell_error_chain::message_chain;
use lavashell_error_chain::next_step::{NamesNextStep, NextStep};
use lavashell_platform::{CacheFile, CacheFileError, CacheFileWriter, RendererStart};
use lavashell_vulkan::{MeasuredShaderCalibration, OfferedShaderCalibration, ShaderProbes};

pub(super) struct StoredShaderCalibration {
    file: CacheFile,
    bytes: Option<Vec<u8>>,
}

pub(super) struct PersistedShaderCalibration {
    measured: MeasuredShaderCalibration,
    writer: CacheFileWriter,
}

impl StoredShaderCalibration {
    pub(super) fn read(file: CacheFile) -> Self {
        let bytes = file.read().unwrap_or_else(|failure| {
            log::warn!(
                "the shader calibration file cannot be used, so the renderer measures its GPU \
                 again; the cause: {}. {}",
                message_chain(&failure),
                failure.next_step()
            );
            None
        });
        Self { file, bytes }
    }

    pub(super) fn offer(&self, offered: &mut OfferedShaderCalibration) {
        if let Some(bytes) = &self.bytes {
            offered.offer(bytes.clone());
        }
    }

    pub(super) fn open(
        self,
        offered: &OfferedShaderCalibration,
    ) -> Option<PersistedShaderCalibration> {
        match CacheFileWriter::start(self.file, self.bytes, warn_of_failed_write) {
            Ok(writer) => Some(PersistedShaderCalibration {
                measured: offered.measured().clone(),
                writer,
            }),
            Err(failure) => {
                log::warn!(
                    "the renderer cannot start the thread that writes its shader calibration, so \
                     it measures its GPU again at the next start; the cause: {}. {}",
                    message_chain(&failure),
                    NextStep::FreeSystemResources
                );
                None
            }
        }
    }
}

pub(super) const fn shader_probes(start: RendererStart) -> ShaderProbes {
    match start {
        RendererStart::Initial => ShaderProbes::Allowed,
        RendererStart::ReplacingALostDevice => ShaderProbes::Forbidden,
    }
}

fn warn_of_failed_write(failure: CacheFileError) {
    let next_step = failure.next_step();
    log::warn!(
        "the shader calibration file cannot be written, so the app measures its GPU again at the \
         next start; the cause: {}. {next_step}",
        message_chain(failure)
    );
}

impl PersistedShaderCalibration {
    pub(super) fn flush(&self) {
        let Some(record) = self.measured.take() else {
            return;
        };
        if let Err(stopped) = self.writer.replace(record) {
            log::warn!(
                "the renderer cannot hand its shader calibration to be written, so the app \
                 measures its GPU again at the next start; the cause: {}. {}",
                message_chain(stopped),
                NextStep::ReportTheFailure
            );
        }
    }
}

impl Drop for PersistedShaderCalibration {
    fn drop(&mut self) {
        let stopped = match self.measured.take() {
            Some(last) => self.writer.replace_and_stop(last),
            None => self.writer.stop(),
        };
        if let Err(failure) = stopped {
            log::warn!(
                "the thread that writes the shader calibration failed, so the app may measure its \
                 GPU again at the next start; the cause: {}. {}",
                message_chain(&failure),
                NextStep::ReportTheFailure
            );
        }
    }
}

#[cfg(test)]
mod tests;
