// SPDX-License-Identifier: GPL-3.0-only
use crate::pipelines::WebGpuPipelines;
use std::sync::Arc;

#[derive(Default)]
pub struct OfferedWebGpuPipelines {
    pipelines: Option<Arc<WebGpuPipelines>>,
}

impl OfferedWebGpuPipelines {
    pub fn offer(&mut self, pipelines: Arc<WebGpuPipelines>) {
        self.pipelines = Some(pipelines);
    }

    #[must_use]
    pub fn pipelines(&self) -> Option<&Arc<WebGpuPipelines>> {
        self.pipelines.as_ref()
    }
}

impl From<Arc<WebGpuPipelines>> for OfferedWebGpuPipelines {
    fn from(pipelines: Arc<WebGpuPipelines>) -> Self {
        Self {
            pipelines: Some(pipelines),
        }
    }
}
