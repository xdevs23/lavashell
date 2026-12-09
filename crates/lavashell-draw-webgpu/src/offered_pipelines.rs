// SPDX-License-Identifier: GPL-3.0-only
use crate::pipelines::WebGpuPipelines;
use lavashell_draw::DrawError;
use std::sync::Arc;

enum OfferedState {
    Ready(Arc<WebGpuPipelines>),
    Failed(Arc<DrawError>),
}

#[derive(Default)]
pub struct OfferedWebGpuPipelines {
    state: Option<OfferedState>,
}

impl OfferedWebGpuPipelines {
    pub fn offer(&mut self, pipelines: Arc<WebGpuPipelines>) {
        self.state = Some(OfferedState::Ready(pipelines));
    }

    pub fn fail(&mut self, error: Arc<DrawError>) {
        self.state = Some(OfferedState::Failed(error));
    }

    #[must_use]
    pub(crate) fn state(&self) -> Option<Result<&Arc<WebGpuPipelines>, &Arc<DrawError>>> {
        match &self.state {
            Some(OfferedState::Ready(pipelines)) => Some(Ok(pipelines)),
            Some(OfferedState::Failed(error)) => Some(Err(error)),
            None => None,
        }
    }
}

impl From<Arc<WebGpuPipelines>> for OfferedWebGpuPipelines {
    fn from(pipelines: Arc<WebGpuPipelines>) -> Self {
        Self {
            state: Some(OfferedState::Ready(pipelines)),
        }
    }
}
