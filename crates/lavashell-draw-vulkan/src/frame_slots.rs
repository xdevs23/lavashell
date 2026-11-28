// SPDX-License-Identifier: GPL-3.0-only
use crate::error::{BackendStep, VulkanDrawError};
use crate::packing::FrameData;
use crate::pipelines::SetLayouts;
use crate::resources::{BufferGrowth, GrowingBuffer, SetPool};
use crate::steps::{BlurJob, Step};
use crate::texture_sets::{TextureSet, TextureSets};
use lavashell_vulkan::{Buffer, Commands, DescriptorPool, DescriptorSet, Device, Submitted};
use std::collections::VecDeque;
use std::sync::Arc;

pub(crate) struct FramePools {
    pub(crate) textures: TextureSets<Arc<DescriptorPool>>,
    pub(crate) blur: Arc<DescriptorPool>,
}

pub(crate) struct FrameBindings {
    pub(crate) frame_set: Arc<DescriptorSet>,
    pub(crate) paints: Arc<Buffer>,
    pub(crate) pools: FramePools,
}

#[derive(Default)]
struct SetCounts {
    textures: TextureSets<usize>,
    blur: usize,
}

struct FrameBuffers {
    instances: GrowingBuffer,
    outlines: GrowingBuffer,
    paints: GrowingBuffer,
    readback: GrowingBuffer,
    frame_set: Option<Arc<DescriptorSet>>,
}

struct SetPools {
    frame: SetPool,
    textures: TextureSets<SetPool>,
    blur: SetPool,
}

pub(crate) struct FrameSlot {
    buffers: FrameBuffers,
    pools: SetPools,
}

const FRAMES_IN_FLIGHT: usize = 2;

#[derive(Default)]
pub(crate) struct FrameSlots {
    idle: Vec<(Commands, FrameSlot)>,
    in_flight: VecDeque<(Submitted, FrameSlot)>,
}

impl SetCounts {
    fn of(steps: &[Step]) -> Self {
        let mut counts = Self::default();
        for step in steps {
            let (runs, blur) = match step {
                Step::Geometry { runs, .. } => (runs.as_slice(), None),
                Step::Backdrop { blur, run, .. } => (std::slice::from_ref(run), Some(blur)),
                Step::Composite { blur, run, .. } => (std::slice::from_ref(run), blur.as_ref()),
            };
            let sets = (runs.iter()).filter_map(|run| TextureSet::of(run.brushing, run.route));
            for set in sets {
                counts.textures[set] += 1;
            }
            counts.blur += blur.map_or(0, BlurJob::passes);
        }
        counts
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
                instances: GrowingBuffer::storage(),
                outlines: GrowingBuffer::storage(),
                paints: GrowingBuffer::storage(),
                readback: GrowingBuffer::readback(),
                frame_set: None,
            },
            pools: SetPools {
                frame: pool(&sets.frame),
                textures: TextureSets {
                    layer: pool(&sets.textures.layer),
                    destination: pool(&sets.textures.destination),
                    layer_and_destination: pool(&sets.textures.layer_and_destination),
                },
                blur: pool(&sets.blur),
            },
        }
    }

    pub(crate) fn bind(
        &mut self,
        device: &Arc<Device>,
        frame: &FrameData,
    ) -> Result<FrameBindings, VulkanDrawError> {
        let buffers = &mut self.buffers;
        let uploads = [
            buffers
                .instances
                .upload(device, bytemuck::cast_slice(&frame.instances))?,
            buffers
                .outlines
                .upload(device, bytemuck::cast_slice(&frame.outlines))?,
            buffers
                .paints
                .upload(device, bytemuck::cast_slice(&frame.paints))?,
        ];
        let grown = (uploads.iter()).any(|upload| upload.1 == BufferGrowth::Grown);
        let frame_set = if let (Some(frame_set), false) = (&buffers.frame_set, grown) {
            Arc::clone(frame_set)
        } else {
            buffers.frame_set = None;
            let bind = VulkanDrawError::at(BackendStep::BindFrameData);
            let mut frame_set = (self.pools.frame.reserve(1)?.allocate())
                .map_err(VulkanDrawError::at(BackendStep::BindFrameData))?;
            for (binding, upload) in (0..).zip(&uploads) {
                frame_set
                    .write_storage_buffer(binding, &upload.0)
                    .map_err(&bind)?;
            }
            let frame_set = Arc::new(frame_set);
            buffers.frame_set = Some(Arc::clone(&frame_set));
            frame_set
        };
        let [
            _instances_in_the_frame_set,
            _outlines_in_the_frame_set,
            paints,
        ] = uploads;
        let counts = SetCounts::of(&frame.steps);
        let textures = &mut self.pools.textures;
        Ok(FrameBindings {
            frame_set,
            paints: paints.0,
            pools: FramePools {
                textures: TextureSets {
                    layer: textures.layer.reserve(counts.textures.layer)?,
                    destination: textures.destination.reserve(counts.textures.destination)?,
                    layer_and_destination: textures
                        .layer_and_destination
                        .reserve(counts.textures.layer_and_destination)?,
                },
                blur: self.pools.blur.reserve(counts.blur)?,
            },
        })
    }

    pub(crate) fn readback(
        &mut self,
        device: &Arc<Device>,
        bytes: usize,
    ) -> Result<Arc<Buffer>, VulkanDrawError> {
        let (buffer, _growth_needs_no_rebinding) =
            self.buffers.readback.with_room(device, bytes)?;
        Ok(buffer)
    }
}

impl FrameSlots {
    pub(crate) fn take(
        &mut self,
        device: &Arc<Device>,
        sets: &SetLayouts,
    ) -> Result<(Commands, FrameSlot), VulkanDrawError> {
        if let Some(idle) = self.idle.pop() {
            return Ok(idle);
        }
        if self.in_flight.len() >= FRAMES_IN_FLIGHT
            && let Some((oldest, slot)) = self.in_flight.pop_front()
        {
            return Ok((waited(oldest.reclaim())?, slot));
        }
        let commands =
            Commands::new(device).map_err(VulkanDrawError::at(BackendStep::RecordFrame))?;
        Ok((commands, FrameSlot::new(sets)))
    }

    pub(crate) fn submitted(&mut self, submitted: Submitted, slot: FrameSlot) {
        self.in_flight.push_back((submitted, slot));
    }

    pub(crate) fn completed(
        &mut self,
        submitted: Submitted,
        slot: FrameSlot,
    ) -> Result<(), VulkanDrawError> {
        self.idle.push((waited(submitted.reclaim())?, slot));
        Ok(())
    }
}

#[cfg(test)]
mod tests;
