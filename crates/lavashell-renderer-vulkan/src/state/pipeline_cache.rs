// SPDX-License-Identifier: GPL-3.0-only
use lavashell_error_chain::message_chain;
use lavashell_error_chain::next_step::NamesNextStep;
use lavashell_platform::PipelineCacheFile;
use lavashell_store::Store;
use lavashell_vulkan::{Device, OfferedPipelineCache, PipelineCache};
use std::sync::Arc;

pub(super) struct StoredPipelineCache {
    file: PipelineCacheFile,
    bytes: Option<Vec<u8>>,
}

pub(super) struct PersistedPipelineCache {
    file: PipelineCacheFile,
    cache: Arc<PipelineCache>,
    persisted_bytes: Option<Vec<u8>>,
    pipelines_at_last_attempt: u64,
    pipelines_at_last_flush: u64,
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
        let cache = offered.get::<OfferedPipelineCache>()?.cache(device);
        match cache {
            Ok(cache) => Some(PersistedPipelineCache {
                file: self.file,
                cache,
                persisted_bytes: self.bytes,
                pipelines_at_last_attempt: 0,
                pipelines_at_last_flush: 0,
            }),
            Err(failure) => {
                log::warn!(
                    "the renderer cannot open its pipeline cache, so it does not keep the GPU \
                     pipelines it builds for the next start; the cause: {}. {}",
                    message_chain(&failure),
                    failure.next_step()
                );
                None
            }
        }
    }
}

impl PersistedPipelineCache {
    pub(super) fn flush(&mut self) {
        let built = self.cache.pipelines_built();
        if built == self.pipelines_at_last_attempt {
            return;
        }
        self.pipelines_at_last_attempt = built;
        self.save(built);
    }

    fn save(&mut self, built: u64) {
        if built == self.pipelines_at_last_flush {
            return;
        }
        match self.cache.bytes() {
            Ok(bytes) if self.persisted_bytes.as_ref() == Some(&bytes) => {
                self.pipelines_at_last_flush = built;
            }
            Ok(bytes) => match self.file.replace(&bytes) {
                Ok(()) => {
                    self.persisted_bytes = Some(bytes);
                    self.pipelines_at_last_flush = built;
                }
                Err(failure) => log::warn!(
                    "the pipeline cache file cannot be written, so the app builds its GPU \
                     pipelines anew at the next start; the cause: {}. {}",
                    message_chain(&failure),
                    failure.next_step()
                ),
            },
            Err(failure) => log::warn!(
                "the renderer cannot read its pipeline cache back from the GPU, so the app builds \
                 its GPU pipelines anew at the next start; the cause: {}. {}",
                message_chain(&failure),
                failure.next_step()
            ),
        }
    }
}

impl Drop for PersistedPipelineCache {
    fn drop(&mut self) {
        self.save(self.cache.pipelines_built());
    }
}
