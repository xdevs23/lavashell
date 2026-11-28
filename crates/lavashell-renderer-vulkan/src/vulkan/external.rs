// SPDX-License-Identifier: GPL-3.0-only

mod allocation;
mod release;
#[cfg(test)]
mod tests;

use super::completion::finish_completed;
use super::deferred_release::{DeferredRelease, ReleaseQueue};
use super::skia_handoff::{assume_skia_state, set_texture_states, submit_recorded};
use super::{CompletedScene, Completion, PendingScene, SceneCompletion, VulkanRenderer};
use crate::Error;
use allocation::{ACQUIRED, Allocation};
use lavashell_renderer::{FailureList, SceneImage, SceneImageLease};
use lavashell_vulkan::{
    ExportableImage, ExternalRelease, HeldImage, Image, PendingExternalRelease, Recording, Status,
    Submitted,
};
pub use release::{CompletedRelease, PendingRelease, ReleaseProgress};
use skia_safe::gpu::{self, SurfaceOrigin, vk as skvk};
use skia_safe::{AlphaType, ColorSpace, ColorType};
use std::rc::Rc;
use std::sync::{Arc, Weak};
use std::time::Duration;

pub trait SceneLease: Send + Sync {
    fn hand_back(&self, release: ExternalRelease);
}

pub struct ExternalImage {
    release: Option<ExternalRelease>,
    lease: Arc<dyn SceneLease>,
}

impl ExternalImage {
    pub fn release(
        recording: Recording,
        image: ExportableImage,
        lease: Arc<dyn SceneLease>,
    ) -> Result<Self, Error> {
        let completed = PendingRelease::submit(recording, image, lease)?.wait()?;
        Ok(completed.image)
    }
}

impl Drop for ExternalImage {
    fn drop(&mut self) {
        if let Some(release) = self.release.take() {
            self.lease.hand_back(release);
        }
    }
}

#[derive(Default)]
pub(super) struct Imports {
    allocations: Vec<Imported>,
    queued: ReleaseQueue<Leased>,
    released: Vec<Released>,
    evicted: Vec<Evicted>,
    kept_until_idle: Vec<KeptUntilIdle>,
}

struct Imported {
    owner: Weak<Image>,
    allocation: Rc<Allocation>,
}

pub(super) struct Leased {
    allocation: Rc<Allocation>,
    source: Arc<dyn SceneLease>,
    acquired: Submitted,
    held: HeldImage,
}

struct Released {
    allocation: Rc<Allocation>,
    acquired: Submitted,
    handed_back: PendingExternalRelease,
    source: Arc<dyn SceneLease>,
}

impl Released {
    fn status(&self) -> Result<Status, lavashell_vulkan::Error> {
        Ok(
            match (self.acquired.status()?, self.handed_back.status()?) {
                (Status::Complete, Status::Complete) => Status::Complete,
                _ => Status::Pending,
            },
        )
    }

    fn reclaim(self) -> Result<(), Error> {
        let acquired = self.acquired.reclaim().map_err(Error::ReleaseSceneStatus)?;
        let (release, handed_back) =
            (self.handed_back.finish()).map_err(Error::ReleaseSceneStatus)?;
        self.allocation.returned([acquired, handed_back]);
        self.source.hand_back(release);
        Ok(())
    }
}

struct Evicted {
    completion: Completion,
    allocations: Vec<Rc<Allocation>>,
}

impl Evicted {
    fn finish(self) {
        drop(self.allocations);
    }
}

enum KeptUntilIdle {
    HandBack(Leased),
    Release(Rc<Allocation>, Submitted),
    Eviction(Rc<Allocation>),
}

impl KeptUntilIdle {
    fn release(self) {
        match self {
            Self::HandBack(leased) => drop(leased),
            Self::Release(allocation, acquired) => drop((allocation, acquired)),
            Self::Eviction(allocation) => drop(allocation),
        }
    }
}

impl Imports {
    pub fn clear(&mut self) {
        self.released.clear();
        self.evicted.clear();
        self.kept_until_idle
            .drain(..)
            .for_each(KeptUntilIdle::release);
        self.allocations.clear();
    }

    fn drop_finished(&mut self) -> Result<(), Error> {
        let mut failures = FailureList::default();
        failures.add(finish_completed(
            &mut self.evicted,
            |evicted| &evicted.completion,
            Evicted::finish,
        ));
        for released in std::mem::take(&mut self.released) {
            match released.status() {
                Ok(Status::Pending) => self.released.push(released),
                Ok(Status::Complete) => failures.add(released.reclaim()),
                Err(error) => {
                    self.released.push(released);
                    failures.push(Error::ReleaseSceneStatus(error));
                }
            }
        }
        failures.into_result()
    }
}

pub(super) struct Lease {
    leased: Option<Leased>,
    hand_back: DeferredRelease<Leased>,
}

impl SceneImageLease for Lease {}

impl Drop for Lease {
    fn drop(&mut self) {
        if let Some(leased) = self.leased.take() {
            let _dropped_after_the_renderer = self.hand_back.defer(leased);
        }
    }
}

impl VulkanRenderer {
    pub fn poll_scene_imports(&mut self) -> Result<(), Error> {
        let queued = self.imported.queued.take_deferred();
        let mut failures = FailureList::default();
        failures.add(self.hand_back(queued));
        failures.add(self.imported.drop_finished());
        failures.add(self.evict_dropped());
        failures.into_result()
    }

    fn hand_back(&mut self, queued: Vec<Leased>) -> Result<(), Error> {
        if queued.is_empty() {
            return Ok(());
        }
        let general = skvk::mutable_texture_states::new_vulkan(
            skvk::ImageLayout::GENERAL,
            self.context.device().queue_family(),
        );
        let textures = queued.iter().map(|leased| &leased.allocation.texture);
        let moved =
            set_texture_states(&mut self.context, textures, &general, Error::HandBackScenes);
        let imports = &mut self.imported;
        if let Err(error) = moved {
            let failed = queued.into_iter().map(KeptUntilIdle::HandBack);
            imports.kept_until_idle.extend(failed);
            return Err(error);
        }
        let mut failures = FailureList::default();
        for Leased {
            allocation,
            source,
            acquired,
            held,
        } in queued
        {
            let handed_back = allocation.recording().and_then(|mut recording| {
                // SAFETY: `set_backend_texture_state` succeeded for every queued image. The flush above submitted the
                // move into GENERAL on this queue before this recording. Only Skia tracks that layout.
                unsafe { assume_skia_state(&mut recording, held.image(), ACQUIRED) }?;
                held.release(recording)
            });
            match handed_back {
                Ok(handed_back) => imports.released.push(Released {
                    allocation,
                    acquired,
                    handed_back,
                    source,
                }),
                Err(error) => {
                    let failed = KeptUntilIdle::Release(allocation, acquired);
                    imports.kept_until_idle.push(failed);
                    failures.push(Error::ReleaseScene(error));
                }
            }
        }
        failures.into_result()
    }

    fn evict_dropped(&mut self) -> Result<(), Error> {
        let imports = &mut self.imported;
        let (dropped, kept) = std::mem::take(&mut imports.allocations)
            .into_iter()
            .partition::<Vec<_>, _>(|imported| {
                imported.owner.strong_count() == 0 && Rc::strong_count(&imported.allocation) == 1
            });
        imports.allocations = kept;
        if dropped.is_empty() {
            return Ok(());
        }
        let purged =
            (self.context).purge_unlocked_resources(gpu::PurgeResourceOptions::AllResources);
        let allocations = dropped.into_iter().map(|imported| imported.allocation);
        match submit_recorded(purged)
            .and_then(|()| Completion::after_submitted(self.context.device()))
        {
            Ok(completion) => {
                imports.evicted.push(Evicted {
                    completion,
                    allocations: allocations.collect(),
                });
                Ok(())
            }
            Err(error) => {
                let failed = allocations.map(KeptUntilIdle::Eviction);
                imports.kept_until_idle.extend(failed);
                Err(error)
            }
        }
    }

    pub fn import_scene(
        &mut self,
        mut external: ExternalImage,
        generation: u64,
        produced_at: Duration,
    ) -> Result<PendingScene, Error> {
        self.poll_scene_imports()?;
        let release = external.release.take().ok_or(Error::SceneHandedBack)?;
        let allocation = self.imported_allocation(&release)?;
        let (acquired, held) = allocation.acquire(release)?;
        let image = gpu::images::borrow_texture_from(
            &mut self.context,
            &allocation.texture,
            SurfaceOrigin::TopLeft,
            ColorType::SRGBA8888,
            AlphaType::Opaque,
            ColorSpace::new_srgb_linear(),
        );
        let lease = Lease {
            leased: Some(Leased {
                allocation,
                source: external.lease.clone(),
                acquired,
                held,
            }),
            hand_back: self.imported.queued.create_handle(),
        };
        let image = image.ok_or(Error::WrapScene)?;
        Ok(PendingScene {
            scene: CompletedScene {
                generation,
                produced_at,
                content: SceneImage::new(&self.context, image, Some(Box::new(lease))),
            },
            completion: SceneCompletion::already_written(),
        })
    }

    fn imported_allocation(&mut self, release: &ExternalRelease) -> Result<Rc<Allocation>, Error> {
        let imports = &mut self.imported;
        let owner = release.exported_from();
        let existing =
            (imports.allocations.iter()).find(|imported| Weak::ptr_eq(&imported.owner, &owner));
        if let Some(imported) = existing {
            return Ok(imported.allocation.clone());
        }
        let allocation = Rc::new(Allocation::import(self.context.device(), release)?);
        imports.allocations.push(Imported {
            owner,
            allocation: allocation.clone(),
        });
        Ok(allocation)
    }
}
