// SPDX-License-Identifier: GPL-3.0-only
use crate::error::{BackendStep, VulkanDrawError};
use crate::level_generation::GeneratedLevels;
use std::thread::{self, JoinHandle};

type Release = JoinHandle<Result<(), lavashell_vulkan::Error>>;

#[derive(Default)]
pub(crate) struct GenerationReleases {
    pending: Vec<Release>,
}

impl GenerationReleases {
    pub(crate) fn release_once_finished(
        &mut self,
        generated: GeneratedLevels,
    ) -> Result<(), VulkanDrawError> {
        let release = thread::Builder::new()
            .name(String::from("image-level-release"))
            .spawn(move || generated.release())
            .map_err(VulkanDrawError::SpawnLevelRelease)?;
        self.pending.push(release);
        Ok(())
    }

    pub(crate) fn join_finished(&mut self) -> Result<(), VulkanDrawError> {
        let (finished, pending): (Vec<_>, Vec<_>) = std::mem::take(&mut self.pending)
            .into_iter()
            .partition(Release::is_finished);
        self.pending = pending;
        finished
            .into_iter()
            .try_for_each(|release| {
                release
                    .join()
                    .unwrap_or_else(|panic| std::panic::resume_unwind(panic))
            })
            .map_err(VulkanDrawError::at(BackendStep::GenerateImageLevels))
    }
}

impl Drop for GenerationReleases {
    fn drop(&mut self) {
        for release in self.pending.drain(..) {
            match release.join() {
                Ok(failure_after_the_last_draw) => drop(failure_after_the_last_draw),
                Err(panic) if !thread::panicking() => std::panic::resume_unwind(panic),
                Err(panic_while_unwinding) => drop(panic_while_unwinding),
            }
        }
    }
}
