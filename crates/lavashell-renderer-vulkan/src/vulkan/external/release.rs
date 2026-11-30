// SPDX-License-Identifier: GPL-3.0-only

use super::ExternalImage;
use crate::Error;
use lavashell_vulkan::{
    Commands, ExportableImage, LentRelease, PendingExternalRelease, Recording, ReleaseLender,
    Status,
};
use std::sync::Arc;

pub struct PendingRelease {
    release: PendingExternalRelease,
    lender: Arc<dyn ReleaseLender>,
}

pub struct CompletedRelease {
    pub image: ExternalImage,
    pub commands: Commands,
}

pub enum ReleaseProgress {
    Pending(PendingRelease),
    Complete(CompletedRelease),
}

impl PendingRelease {
    pub fn submit(
        recording: Recording,
        image: ExportableImage,
        lender: Arc<dyn ReleaseLender>,
    ) -> Result<Self, Error> {
        let release = (image.release(recording)).map_err(Error::ExportScene)?;
        Ok(Self { release, lender })
    }

    pub fn poll(self) -> Result<ReleaseProgress, Error> {
        match self.release.status().map_err(Error::ExportScene)? {
            Status::Pending => Ok(ReleaseProgress::Pending(self)),
            Status::Complete => self.wait().map(ReleaseProgress::Complete),
        }
    }

    pub fn wait(self) -> Result<CompletedRelease, Error> {
        let (release, commands) = self.release.finish().map_err(Error::ExportScene)?;
        let image = ExternalImage {
            lent: LentRelease::new(release, self.lender),
        };
        Ok(CompletedRelease { image, commands })
    }
}
