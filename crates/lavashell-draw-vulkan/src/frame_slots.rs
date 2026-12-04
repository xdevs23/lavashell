// SPDX-License-Identifier: GPL-3.0-only
use crate::error::{BackendStep, CountedValue, VulkanDrawError};
use crate::external_layouts::ExternalSet;
use crate::frame_root::ReadImage;
use crate::frame_texture_sets::{FrameTextureSets, ReservedSets, TextureLayout};
use crate::packing::{FrameData, TimedSpan};
use crate::pipelines::{Pipelines, SetLayouts};
use crate::resources::{BufferGrowth, GrowingBuffer, SetPool};
use crate::steps::{BlurJob, Step};
use crate::texture_sets::{TextureSet, TextureSets};
use lavashell_draw::{DrawError, FrameId, FrameTimings, FramesInFlight, PassTiming, TimingLabel};
use lavashell_vulkan::{
    Buffer, Commands, DescriptorPool, DescriptorSet, Device, GpuTimer, SpanTime, Status, Submitted,
    TimestampClock,
};
use std::collections::hash_map::Entry;
use std::collections::{HashMap, HashSet, VecDeque};
use std::num::NonZeroU32;
use std::sync::Arc;

pub(crate) struct FrameBindings {
    pub(crate) frame_set: Arc<DescriptorSet>,
    pub(crate) words: Arc<Buffer>,
    pub(crate) textures: FrameTextureSets,
    pub(crate) blur: Arc<DescriptorPool>,
}

#[derive(Default)]
struct SetCounts {
    textures: TextureSets<usize>,
    external: HashMap<ExternalSet, usize>,
    blur: usize,
}

struct BoundFrameSet {
    set: Arc<DescriptorSet>,
    space: Arc<Buffer>,
}

struct FrameBuffers {
    instance_order: GrowingBuffer,
    staged: GrowingBuffer,
    working_readback: GrowingBuffer,
    output_readback: GrowingBuffer,
    frame_set: Option<BoundFrameSet>,
}

struct SetPools {
    frame: SetPool,
    textures: TextureSets<SetPool>,
    external: HashMap<ExternalSet, SetPool>,
    blur: SetPool,
}

struct SlotTimes {
    frame: FrameId,
    labels: Vec<TimingLabel>,
    timer: Option<Arc<GpuTimer>>,
}

pub(crate) struct FrameSlot {
    buffers: FrameBuffers,
    pools: SetPools,
    timer: Option<Arc<GpuTimer>>,
    times: Option<SlotTimes>,
    frame: u64,
}

pub(crate) const FRAMES_IN_FLIGHT: usize = 2;

#[derive(Default)]
pub(crate) struct FrameSlots {
    idle: VecDeque<(Commands, FrameSlot)>,
    in_flight: VecDeque<(Submitted, FrameSlot)>,
    finished_timings: Vec<FrameTimings>,
    taken: u64,
}

impl SetCounts {
    fn of(steps: &[Step]) -> Self {
        let mut counts = Self::default();
        let mut over_no_layer = HashSet::new();
        for step in steps {
            for run in step.runs() {
                let Some(layout) = TextureLayout::of(run) else {
                    continue;
                };
                if layout.samples_a_layer() || over_no_layer.insert((layout, run.mask, &run.image))
                {
                    counts.add(layout);
                }
            }
            counts.textures[TextureSet::Layer] += step.copy_passes();
            counts.blur += step.blurs().into_iter().map(BlurJob::passes).sum::<usize>();
        }
        counts
    }

    fn add(&mut self, layout: TextureLayout) {
        match layout {
            TextureLayout::Textures(set) => self.textures[set] += 1,
            TextureLayout::External(set) => *self.external.entry(set).or_default() += 1,
        }
    }
}

fn waited<T>(result: Result<T, lavashell_vulkan::Error>) -> Result<T, VulkanDrawError> {
    result.map_err(VulkanDrawError::at(BackendStep::WaitForFrame))
}

impl FrameSlot {
    fn new(sets: &SetLayouts) -> Self {
        let pool = |layout: &Arc<_>| SetPool::new(Arc::clone(layout));
        Self {
            buffers: FrameBuffers {
                instance_order: GrowingBuffer::storage(),
                staged: GrowingBuffer::staging(),
                working_readback: GrowingBuffer::readback(),
                output_readback: GrowingBuffer::readback(),
                frame_set: None,
            },
            pools: SetPools {
                frame: pool(&sets.frame),
                textures: TextureSets::build(|set| pool(&sets.textures[set])),
                external: HashMap::new(),
                blur: pool(&sets.blur),
            },
            timer: None,
            times: None,
            frame: 0,
        }
    }

    pub(crate) fn time(
        &mut self,
        frame: FrameId,
        clock: &TimestampClock,
        spans: &[TimedSpan],
    ) -> Result<Option<Arc<GpuTimer>>, VulkanDrawError> {
        let labels = spans.iter().map(|span| span.label).collect();
        let count =
            u32::try_from(spans.len()).map_err(VulkanDrawError::range(CountedValue::TimedSpans))?;
        let Some(needed) = NonZeroU32::new(count) else {
            self.times = Some(SlotTimes {
                frame,
                labels,
                timer: None,
            });
            return Ok(None);
        };
        let timer = match self.timer.take() {
            Some(timer) if timer.spans() >= needed => timer,
            _ => Arc::new(
                GpuTimer::new(clock, needed)
                    .map_err(VulkanDrawError::at(BackendStep::TimePasses))?,
            ),
        };
        self.timer = Some(Arc::clone(&timer));
        self.times = Some(SlotTimes {
            frame,
            labels,
            timer: Some(Arc::clone(&timer)),
        });
        Ok(Some(timer))
    }

    fn reclaim(
        &mut self,
        submitted: Submitted,
    ) -> Result<(Commands, Option<FrameTimings>), VulkanDrawError> {
        let Some(SlotTimes {
            frame,
            labels,
            timer,
        }) = self.times.take()
        else {
            return Ok((waited(submitted.reclaim())?, None));
        };
        let Some(timer) = timer else {
            let passes = Vec::new();
            return Ok((
                waited(submitted.reclaim())?,
                Some(FrameTimings { frame, passes }),
            ));
        };
        let (commands, span_times) = waited(submitted.reclaim_timed(&timer))?;
        let passes = (labels.into_iter().zip(span_times))
            .map(|(label, span_time)| match span_time {
                SpanTime::Elapsed(elapsed) => Ok(PassTiming { label, elapsed }),
                SpanTime::Unstamped => Err(VulkanDrawError::UnstampedPass { label }),
            })
            .collect::<Result<_, _>>()?;
        Ok((commands, Some(FrameTimings { frame, passes })))
    }

    pub(crate) fn bind(
        &mut self,
        device: &Arc<Device>,
        pipelines: &Pipelines,
        frame: &FrameData,
        space: &Arc<Buffer>,
    ) -> Result<FrameBindings, VulkanDrawError> {
        let buffers = &mut self.buffers;
        let (order, growth) =
            (buffers.instance_order).upload(device, bytemuck::cast_slice(&frame.instance_order))?;
        let frame_set = match &buffers.frame_set {
            Some(bound) if growth == BufferGrowth::Kept && Arc::ptr_eq(&bound.space, space) => {
                Arc::clone(&bound.set)
            }
            Some(_) | None => {
                buffers.frame_set = None;
                let bind = VulkanDrawError::at(BackendStep::BindFrameData);
                let mut set = (self.pools.frame.reserve(1)?.allocate())
                    .map_err(VulkanDrawError::at(BackendStep::BindFrameData))?;
                for (binding, buffer) in (0..).zip([space, space, space, &order]) {
                    set.write_storage_buffer(binding, buffer).map_err(&bind)?;
                }
                let set = Arc::new(set);
                buffers.frame_set = Some(BoundFrameSet {
                    set: Arc::clone(&set),
                    space: Arc::clone(space),
                });
                set
            }
        };
        let counts = SetCounts::of(&frame.steps);
        let external = (counts.external.into_iter())
            .map(|(set, sets)| {
                let pool = match self.pools.external.entry(set) {
                    Entry::Occupied(known) => known.into_mut(),
                    Entry::Vacant(missing) => missing.insert(SetPool::new(Arc::clone(
                        pipelines.external().set_layout(set)?,
                    ))),
                };
                Ok((set, ReservedSets::new(pool.reserve(sets)?, sets)))
            })
            .collect::<Result<_, VulkanDrawError>>()?;
        let textures = TextureSets::try_build(|set| {
            let sets = counts.textures[set];
            Ok::<_, VulkanDrawError>(ReservedSets::new(
                self.pools.textures[set].reserve(sets)?,
                sets,
            ))
        })?;
        Ok(FrameBindings {
            frame_set,
            words: Arc::clone(space),
            textures: FrameTextureSets::new(textures, external),
            blur: self.pools.blur.reserve(counts.blur)?,
        })
    }

    pub(crate) fn stage(
        &mut self,
        device: &Arc<Device>,
        bytes: &[u8],
    ) -> Result<Arc<Buffer>, VulkanDrawError> {
        let (buffer, _growth_needs_no_rebinding) = self.buffers.staged.upload(device, bytes)?;
        Ok(buffer)
    }

    pub(crate) fn readback(
        &mut self,
        device: &Arc<Device>,
        image: ReadImage,
        bytes: usize,
    ) -> Result<Arc<Buffer>, VulkanDrawError> {
        let readback = match image {
            ReadImage::Working => &mut self.buffers.working_readback,
            ReadImage::Output => &mut self.buffers.output_readback,
        };
        let (buffer, _growth_needs_no_rebinding) = readback.with_room(device, bytes)?;
        Ok(buffer)
    }
}

impl FrameSlots {
    pub(crate) fn take(
        &mut self,
        device: &Arc<Device>,
        sets: &SetLayouts,
    ) -> Result<(Commands, FrameSlot), VulkanDrawError> {
        let (commands, mut slot) = if let Some(reused) = self.take_least_recently_used()? {
            reused
        } else {
            let commands =
                Commands::new(device).map_err(VulkanDrawError::at(BackendStep::RecordFrame))?;
            (commands, FrameSlot::new(sets))
        };
        slot.frame = self.taken;
        self.taken += 1;
        Ok((commands, slot))
    }

    fn take_least_recently_used(
        &mut self,
    ) -> Result<Option<(Commands, FrameSlot)>, VulkanDrawError> {
        if self.idle.len() + self.in_flight.len() < FRAMES_IN_FLIGHT {
            return Ok(None);
        }
        if let Some(idle) = self.idle.pop_front() {
            return Ok(Some(idle));
        }
        (self.in_flight.pop_front())
            .map(|(oldest, mut slot)| {
                let (commands, timings) = slot.reclaim(oldest)?;
                self.finished_timings.extend(timings);
                Ok((commands, slot))
            })
            .transpose()
    }

    pub(crate) fn reclaim_finished(&mut self) -> Result<(), VulkanDrawError> {
        while let Some((oldest, _)) = self.in_flight.front()
            && matches!(waited(oldest.status())?, Status::Complete)
            && let Some((finished, slot)) = self.in_flight.pop_front()
        {
            self.completed(finished, slot)?;
        }
        Ok(())
    }

    fn waits_for_the_oldest(&self) -> bool {
        self.idle.is_empty() && self.in_flight.len() >= FRAMES_IN_FLIGHT
    }

    pub(crate) fn progress(&self) -> Result<FramesInFlight, DrawError> {
        let first_unfinished = (self.in_flight)
            .get(usize::from(self.waits_for_the_oldest()))
            .map_or(self.taken, |(_, slot)| slot.frame);
        FramesInFlight::new(self.taken, first_unfinished)
    }

    pub(crate) fn finish(
        &mut self,
        submitted: Submitted,
        slot: FrameSlot,
        awaits_completion: bool,
    ) -> Result<(), VulkanDrawError> {
        if awaits_completion {
            self.completed(submitted, slot)
        } else {
            self.submitted(submitted, slot);
            Ok(())
        }
    }

    fn submitted(&mut self, submitted: Submitted, slot: FrameSlot) {
        self.in_flight.push_back((submitted, slot));
    }

    fn completed(
        &mut self,
        submitted: Submitted,
        mut slot: FrameSlot,
    ) -> Result<(), VulkanDrawError> {
        let (commands, timings) = slot.reclaim(submitted)?;
        self.finished_timings.extend(timings);
        self.idle.push_back((commands, slot));
        Ok(())
    }

    pub(crate) fn take_finished_timings(&mut self) -> Vec<FrameTimings> {
        std::mem::take(&mut self.finished_timings)
    }
}

#[cfg(test)]
mod tests;
