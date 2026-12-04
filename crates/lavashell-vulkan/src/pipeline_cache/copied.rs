// SPDX-License-Identifier: GPL-3.0-only
use super::{PipelineCache, exclusive, shared};
use crate::Error;
use std::sync::Arc;
use std::sync::atomic::Ordering;

pub struct CopiedPipelineCache {
    original: Arc<PipelineCache>,
    copy: Arc<PipelineCache>,
    built_when_last_merged: u64,
}

impl CopiedPipelineCache {
    pub(super) fn of(original: &Arc<PipelineCache>) -> Result<Self, Error> {
        let copy = PipelineCache::new(&original.device, Some(&original.bytes()?))?;
        Ok(Self {
            original: Arc::clone(original),
            copy,
            built_when_last_merged: 0,
        })
    }

    #[must_use]
    pub const fn cache(&self) -> &Arc<PipelineCache> {
        &self.copy
    }

    pub fn merge_into_original(&mut self) -> Result<(), Error> {
        let built = self.copy.pipelines_built();
        let new = built.saturating_sub(self.built_when_last_merged);
        if new == 0 {
            return Ok(());
        }
        let into = exclusive(&self.original.access);
        let from = shared(&self.copy.access);
        // SAFETY: ash 0.38 offers vkMergePipelineCaches only as an unsafe function. The copy was created on the device
        // of the original, which both keep alive, and the destination is not among the sources. The exclusive access to
        // the original keeps every other use of it out of the call, as the specification requires of the destination
        // cache, and the shared access to the copy keeps every merge into the copy out of it.
        let merged = unsafe {
            (self.original.device.ash())
                .merge_pipeline_caches(self.original.handle, &[self.copy.handle])
        };
        drop((into, from));
        merged.map_err(Error::MergePipelineCaches)?;
        self.built_when_last_merged = built;
        let _built_before = (self.original.pipelines_built).fetch_add(new, Ordering::Relaxed);
        Ok(())
    }
}
