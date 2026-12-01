// SPDX-License-Identifier: GPL-3.0-only
use super::Recording;
use crate::{Device, Error, Image, ImageDescription, ImageState, QueueFamily};
use ash::vk;
use lavashell_actor::lock_ignoring_poison;
use std::sync::{Arc, Mutex, MutexGuard};

pub(crate) const FOREIGN: ImageState =
    ImageState::new(vk::ImageLayout::GENERAL, QueueFamily::Foreign);
const UNWRITTEN: ImageState = ImageState::new(vk::ImageLayout::UNDEFINED, QueueFamily::Device);

pub struct ResidentImage {
    image: Arc<Image>,
    resting: ImageState,
    found_in: Arc<Mutex<ImageState>>,
    cleared_to: Option<vk::ClearColorValue>,
}

pub(super) struct TrackedResident {
    image: Arc<Image>,
    found_in: Arc<Mutex<ImageState>>,
    assumed: ImageState,
    leaves_in: ImageState,
}

pub(super) struct Settled {
    found_in: Arc<Mutex<ImageState>>,
    assumed: ImageState,
    state: ImageState,
}

pub(super) struct LockedSettles<'settles> {
    found: Vec<(MutexGuard<'settles, ImageState>, ImageState)>,
}

impl ResidentImage {
    pub fn new(
        device: &Arc<Device>,
        description: &ImageDescription,
        resting: vk::ImageLayout,
    ) -> Result<Self, Error> {
        let image = Image::new(device, description)?;
        Ok(Self::found_in(
            image,
            ImageState::new(resting, QueueFamily::Device),
            UNWRITTEN,
        ))
    }

    pub fn cleared(
        device: &Arc<Device>,
        description: &ImageDescription,
        resting: vk::ImageLayout,
        color: vk::ClearColorValue,
    ) -> Result<Self, Error> {
        description.require_usage(vk::ImageUsageFlags::TRANSFER_DST)?;
        let image = Image::new(device, description)?;
        Ok(Self {
            cleared_to: Some(color),
            ..Self::found_in(
                image,
                ImageState::new(resting, QueueFamily::Device),
                UNWRITTEN,
            )
        })
    }

    pub(crate) fn found_in(image: Arc<Image>, resting: ImageState, found: ImageState) -> Self {
        Self {
            image,
            resting,
            found_in: Arc::new(Mutex::new(found)),
            cleared_to: None,
        }
    }

    #[must_use]
    pub fn image(&self) -> &Arc<Image> {
        &self.image
    }

    fn found_state(&self) -> ImageState {
        *lock_ignoring_poison(&self.found_in)
    }
}

impl Settled {
    pub(super) fn lock_all(settles: &[Self]) -> Result<LockedSettles<'_>, Error> {
        let mut ordered: Vec<&Self> = settles.iter().collect();
        ordered.sort_by_key(|settled| Arc::as_ptr(&settled.found_in));
        let found = (ordered.into_iter())
            .map(|settled| {
                let found = lock_ignoring_poison(&settled.found_in);
                if *found == settled.assumed {
                    Ok((found, settled.state))
                } else {
                    Err(Error::ResidentMoved {
                        assumed: settled.assumed,
                        found: *found,
                    })
                }
            })
            .collect::<Result<_, _>>()?;
        Ok(LockedSettles { found })
    }
}

impl LockedSettles<'_> {
    pub(super) fn apply(self) {
        for (mut found, state) in self.found {
            *found = state;
        }
    }
}

impl Recording {
    pub fn track_resident(&mut self, resident: &ResidentImage) -> Result<(), Error> {
        let key = resident.image.handle();
        if !self.residents.contains_key(&key) {
            let tracked = self.start_tracking(resident)?;
            let _first_tracking = self.residents.insert(key, tracked);
        }
        Ok(())
    }

    pub fn hand_back_to_foreign(&mut self, resident: &ResidentImage) -> Result<(), Error> {
        self.leave_resident_in(resident, FOREIGN)
    }

    pub(crate) fn leave_resident_in(
        &mut self,
        resident: &ResidentImage,
        state: ImageState,
    ) -> Result<(), Error> {
        let key = resident.image.handle();
        let tracked = match self.residents.remove(&key) {
            Some(known) => known,
            None => self.start_tracking(resident)?,
        };
        let leaving = TrackedResident {
            leaves_in: state,
            ..tracked
        };
        let _untracked = self.residents.insert(key, leaving);
        self.transition(&resident.image, state)
    }

    fn start_tracking(&mut self, resident: &ResidentImage) -> Result<TrackedResident, Error> {
        let assumed = resident.found_state();
        if self.images.state(&resident.image).is_err() {
            self.track(&resident.image, assumed)?;
            if let Some(color) = resident.cleared_to.filter(|_| assumed == UNWRITTEN) {
                self.clear(&resident.image, color)?;
            }
        }
        Ok(TrackedResident {
            image: Arc::clone(&resident.image),
            found_in: Arc::clone(&resident.found_in),
            assumed,
            leaves_in: resident.resting,
        })
    }

    pub(super) fn rest_residents(&mut self) -> Result<Vec<Settled>, Error> {
        (std::mem::take(&mut self.residents).into_values())
            .map(|tracked| {
                self.transition(&tracked.image, tracked.leaves_in)?;
                Ok(Settled {
                    found_in: tracked.found_in,
                    assumed: tracked.assumed,
                    state: tracked.leaves_in,
                })
            })
            .collect()
    }
}
