// SPDX-License-Identifier: GPL-3.0-only
use lavashell_error_chain::message_chain;
use lavashell_error_chain::next_step::{NamesNextStep, NextStep};
use lavashell_platform::{PipelineCacheFile, PipelineCacheFileError, PipelineCacheWriter};
use lavashell_store::Store;
use lavashell_vulkan::{Device, OfferedPipelineCache, PipelineCache};
use std::sync::Arc;

pub(super) struct StoredPipelineCache {
    file: PipelineCacheFile,
    bytes: Option<Vec<u8>>,
}

pub(super) struct PersistedPipelineCache {
    cache: Arc<PipelineCache>,
    writer: PipelineCacheWriter,
    pipelines_at_last_attempt: u64,
    pipelines_handed_to_writer: u64,
}

impl StoredPipelineCache {
    pub(super) fn read(file: PipelineCacheFile) -> Self {
        let bytes = file.read().unwrap_or_else(|failure| {
            log::warn!(
                "the pipeline cache file cannot be used, so the renderer builds its GPU pipelines \
                 anew; the cause: {}. {}",
                message_chain(&failure),
                failure.next_step()
            );
            None
        });
        Self { file, bytes }
    }

    pub(super) fn offer(&self, offered: &mut Store) {
        offered.layer(|layer: &mut OfferedPipelineCache| {
            if let Some(bytes) = &self.bytes {
                layer.offer(bytes.clone());
            }
        });
    }

    pub(super) fn open(
        self,
        offered: &Store,
        device: &Arc<Device>,
    ) -> Option<PersistedPipelineCache> {
        let cache = match offered.get::<OfferedPipelineCache>()?.cache(device) {
            Ok(cache) => cache,
            Err(failure) => {
                log::warn!(
                    "the renderer cannot open its pipeline cache, so it does not keep the GPU \
                     pipelines it builds for the next start; the cause: {}. {}",
                    message_chain(&failure),
                    failure.next_step()
                );
                return None;
            }
        };
        match PipelineCacheWriter::start(self.file, self.bytes, warn_of_failed_write) {
            Ok(writer) => Some(PersistedPipelineCache {
                cache,
                writer,
                pipelines_at_last_attempt: 0,
                pipelines_handed_to_writer: 0,
            }),
            Err(failure) => {
                log::warn!(
                    "the renderer cannot start the thread that writes its pipeline cache, so it \
                     does not keep the GPU pipelines it builds for the next start; the cause: {}. \
                     {}",
                    message_chain(&failure),
                    NextStep::FreeSystemResources
                );
                None
            }
        }
    }
}

fn warn_of_failed_write(failure: PipelineCacheFileError) {
    let next_step = failure.next_step();
    log::warn!(
        "the pipeline cache file cannot be written, so the app builds its GPU pipelines anew at \
         the next start; the cause: {}. {next_step}",
        message_chain(failure)
    );
}

impl PersistedPipelineCache {
    pub(super) fn flush(&mut self) {
        let built = self.cache.pipelines_built();
        if built == self.pipelines_at_last_attempt {
            return;
        }
        self.pipelines_at_last_attempt = built;
        self.hand_to_writer(built);
    }

    #[cfg(test)]
    pub(super) fn wait_until_written(
        &self,
    ) -> Result<(), lavashell_platform::PipelineCacheWriterStopped> {
        self.writer.wait_until_written()
    }

    fn hand_to_writer(&mut self, built: u64) {
        let Some(bytes) = self.unhanded_bytes(built) else {
            return;
        };
        match self.writer.replace(bytes) {
            Ok(()) => self.pipelines_handed_to_writer = built,
            Err(stopped) => log::warn!(
                "the renderer cannot hand its pipeline cache to be written, so the app builds its \
                 GPU pipelines anew at the next start; the cause: {}. {}",
                message_chain(stopped),
                NextStep::ReportTheFailure
            ),
        }
    }

    fn unhanded_bytes(&self, built: u64) -> Option<Vec<u8>> {
        if built == self.pipelines_handed_to_writer {
            return None;
        }
        (self.cache.bytes())
            .inspect_err(|failure| {
                log::warn!(
                    "the renderer cannot read its pipeline cache back from the GPU, so the app \
                     builds its GPU pipelines anew at the next start; the cause: {}. {}",
                    message_chain(failure),
                    failure.next_step()
                );
            })
            .ok()
    }
}

impl Drop for PersistedPipelineCache {
    fn drop(&mut self) {
        let stopped = match self.unhanded_bytes(self.cache.pipelines_built()) {
            Some(last) => self.writer.replace_and_stop(last),
            None => self.writer.stop(),
        };
        if let Err(failure) = stopped {
            log::warn!(
                "the thread that writes the pipeline cache failed, so the app may build its GPU \
                 pipelines anew at the next start; the cause: {}. {}",
                message_chain(&failure),
                NextStep::ReportTheFailure
            );
        }
    }
}
