// SPDX-License-Identifier: GPL-3.0-only
use lavashell_error_chain::message_chain;
use lavashell_error_chain::next_step::NamesNextStep;
use lavashell_platform::PipelineCacheFile;
use lavashell_store::Store;
use lavashell_vulkan::{Device, OfferedPipelineCache, PipelineCache};
use std::sync::Arc;

pub(super) struct PersistedPipelineCache {
    file: PipelineCacheFile,
    cache: Arc<PipelineCache>,
}

impl PersistedPipelineCache {
    pub(super) fn offer(file: &PipelineCacheFile, offered: &mut Store) {
        let stored = file.read().unwrap_or_else(|failure| {
            log::warn!(
                "the pipeline cache file cannot be read, so the renderer builds its GPU pipelines \
                 anew; the cause: {}. {}",
                message_chain(&failure),
                failure.next_step()
            );
            None
        });
        offered.layer(|layer: &mut OfferedPipelineCache| {
            if let Some(bytes) = stored {
                layer.offer(bytes);
            }
        });
    }

    pub(super) fn of_offered(
        file: PipelineCacheFile,
        offered: &Store,
        device: &Arc<Device>,
    ) -> Option<Self> {
        let cache = offered.get::<OfferedPipelineCache>()?.cache(device);
        match cache {
            Ok(cache) => Some(Self { file, cache }),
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

impl Drop for PersistedPipelineCache {
    fn drop(&mut self) {
        match self.cache.bytes() {
            Ok(bytes) => {
                if let Err(failure) = self.file.replace(&bytes) {
                    log::warn!(
                        "the pipeline cache file cannot be written, so the app builds its GPU \
                         pipelines anew at the next start; the cause: {}. {}",
                        message_chain(&failure),
                        failure.next_step()
                    );
                }
            }
            Err(failure) => log::warn!(
                "the renderer cannot read its pipeline cache back from the GPU, so the app builds \
                 its GPU pipelines anew at the next start; the cause: {}. {}",
                message_chain(&failure),
                failure.next_step()
            ),
        }
    }
}
