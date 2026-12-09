// SPDX-License-Identifier: GPL-3.0-only
use crate::scratch_size::grown_scratch_size;
use crate::step_walker::fade_views_needed;
use crate::steps::Step;

pub trait WorkingTargetSource {
    type Target;
    type Scratch;
    type Error;

    fn create_working(&self) -> Result<Self::Target, Self::Error>;
    fn create_destination_copy(&self) -> Result<Self::Target, Self::Error>;
    fn create_scratch(&self, size: [u32; 2]) -> Result<Self::Scratch, Self::Error>;
}

struct ScratchPair<Scratch> {
    size: [u32; 2],
    targets: [Scratch; 2],
}

pub struct WorkingTargets<Target, Scratch> {
    surface: [u32; 2],
    offscreen: Vec<Target>,
    fade_views: Vec<Target>,
    copy: Option<Target>,
    scratch: Option<ScratchPair<Scratch>>,
}

fn fit_pool<Target, Error>(
    pool: &mut Vec<Target>,
    needed: usize,
    create: impl Fn() -> Result<Target, Error>,
) -> Result<(), Error> {
    pool.truncate(needed);
    while pool.len() < needed {
        pool.push(create()?);
    }
    Ok(())
}

impl<Target, Scratch> WorkingTargets<Target, Scratch> {
    #[must_use]
    pub const fn new(surface: [u32; 2]) -> Self {
        Self {
            surface,
            offscreen: Vec::new(),
            fade_views: Vec::new(),
            copy: None,
            scratch: None,
        }
    }

    pub fn prepare<Sampling, Source>(
        &mut self,
        source: &Source,
        offscreen_targets: usize,
        steps: &[Step<Sampling>],
    ) -> Result<(), Source::Error>
    where
        Source: WorkingTargetSource<Target = Target, Scratch = Scratch>,
    {
        let working = || source.create_working();
        fit_pool(&mut self.offscreen, offscreen_targets, working)?;
        fit_pool(&mut self.fade_views, fade_views_needed(steps), working)?;
        let reads_the_destination = steps.iter().any(Step::reads_the_destination);
        self.copy = match (reads_the_destination, self.copy.take()) {
            (true, Some(held)) => Some(held),
            (true, None) => Some(source.create_destination_copy()?),
            (false, _) => None,
        };
        let held = (self.scratch.as_ref()).map_or([0, 0], |scratch| scratch.size);
        if let Some(size) = grown_scratch_size(steps, held, self.surface) {
            self.scratch = Some(ScratchPair {
                size,
                targets: [source.create_scratch(size)?, source.create_scratch(size)?],
            });
        }
        Ok(())
    }

    #[must_use]
    pub fn offscreen(&self) -> &[Target] {
        &self.offscreen
    }

    #[must_use]
    pub fn fade_views(&self) -> &[Target] {
        &self.fade_views
    }

    #[must_use]
    pub const fn copy(&self) -> Option<&Target> {
        self.copy.as_ref()
    }

    #[must_use]
    pub fn scratch(&self) -> Option<&[Scratch; 2]> {
        self.scratch.as_ref().map(|scratch| &scratch.targets)
    }
}
