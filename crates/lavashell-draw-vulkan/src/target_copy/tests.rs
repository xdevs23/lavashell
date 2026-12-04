// SPDX-License-Identifier: GPL-3.0-only
use super::CopyPass;
use crate::error::VulkanDrawError;
use crate::frame_root::texel_bytes;
use crate::frame_texture_sets::{FrameTextureSets, ReservedSets};
use crate::pipelines::{PipelineKey, Pipelines, WORKING_FORMAT};
use crate::recorder::rect_of;
use crate::resources::GrowingBuffer;
use crate::surface_state::ResidentTarget;
use crate::test_device::DeviceTestFailure;
use crate::texture_sets::TextureSets;
use ash::vk;
use lavashell_draw::{PixelExtent, PixelRange, ProgramLayer, WorkingPixel};
use lavashell_vulkan::{
    Commands, CopyExtent, CopyRegion, DebugMessenger, DescriptorPool, Device, Features,
    PipelineCache, RenderAreaGranularity,
};
use std::collections::HashMap;
use std::num::NonZeroU32;
use std::sync::Arc;

const WIDTH: u32 = 96;
const HEIGHT: u32 = 64;

#[derive(Clone, Copy)]
enum Filled {
    Source,
    Destination,
}

impl Filled {
    const fn mark(self) -> f64 {
        match self {
            Self::Source => 0.25,
            Self::Destination => 0.75,
        }
    }
}

fn copied() -> PixelRange {
    PixelRange {
        columns: 13..58,
        rows: 9..41,
    }
}

fn whole() -> Result<PixelRange, DeviceTestFailure> {
    Ok(PixelExtent::new(WIDTH, HEIGHT)?.pixel_range())
}

fn whole_region() -> Result<CopyRegion, DeviceTestFailure> {
    Ok(CopyRegion {
        x: 0,
        y: 0,
        extent: CopyExtent {
            width: NonZeroU32::try_from(WIDTH)?,
            height: NonZeroU32::try_from(HEIGHT)?,
        },
    })
}

fn texel(filled: Filled, (x, y): (u32, u32)) -> Result<[u16; 4], DeviceTestFailure> {
    let at = |coordinate: u32| f64::from(coordinate) / 16.0;
    Ok(WorkingPixel::new([at(x), at(y), filled.mark(), 1.0])?.to_f16_bits()?)
}

fn texels(filled: Filled) -> Result<Vec<[u16; 4]>, DeviceTestFailure> {
    whole()?.pixels().map(|at| texel(filled, at)).collect()
}

fn expected(copied: &PixelRange) -> Result<Vec<[u16; 4]>, DeviceTestFailure> {
    let inside = |(x, y): (u32, u32)| copied.columns.contains(&x) && copied.rows.contains(&y);
    (whole()?.pixels())
        .map(|at| {
            let filled = if inside(at) {
                Filled::Source
            } else {
                Filled::Destination
            };
            texel(filled, at)
        })
        .collect()
}

fn copy_pipelines(device: &Arc<Device>) -> Result<Pipelines, DeviceTestFailure> {
    let mut pipelines =
        Pipelines::new(&PipelineCache::new(device, None)?, &ProgramLayer::default())?;
    pipelines.prepare([PipelineKey::Copy])?;
    Ok(pipelines)
}

fn one_copy_source_set(pipelines: &Pipelines) -> Result<FrameTextureSets, DeviceTestFailure> {
    let textures = TextureSets::try_build(|set| {
        let pool = DescriptorPool::new(&pipelines.shapes().sets.textures[set], NonZeroU32::MIN)
            .map_err(lavashell_vulkan::Error::from)?;
        Ok::<_, DeviceTestFailure>(ReservedSets::new(pool, 1))
    })?;
    Ok(FrameTextureSets::new(textures, HashMap::new()))
}

fn target(
    device: &Arc<Device>,
    pipelines: &Pipelines,
    width: u32,
    height: u32,
) -> Result<ResidentTarget, DeviceTestFailure> {
    let extent = vk::Extent2D { width, height };
    Ok(ResidentTarget::new(
        device,
        &pipelines.shapes().working,
        extent,
    )?)
}

fn copied_texels(
    device: &Arc<Device>,
    copied: &PixelRange,
) -> Result<Vec<[u16; 4]>, DeviceTestFailure> {
    let pipelines = copy_pipelines(device)?;
    let source = target(device, &pipelines, WIDTH, HEIGHT)?;
    let destination = target(device, &pipelines, WIDTH, HEIGHT)?;
    let mut recording = Commands::new(device)?.record()?;
    for (target, filled) in [
        (&source, Filled::Source),
        (&destination, Filled::Destination),
    ] {
        recording.track_resident(target.resident())?;
        let (staged, _growth) =
            GrowingBuffer::staging().upload(device, bytemuck::cast_slice(&texels(filled)?))?;
        recording.copy_buffer_to_image(&staged, target.resident().image(), whole_region()?)?;
    }
    let mut sets = one_copy_source_set(&pipelines)?;
    let mut copy = CopyPass {
        pipeline: pipelines.pipeline(PipelineKey::Copy)?,
        sets: &mut sets,
    };
    copy.record(
        &mut recording,
        source.target(),
        destination.target(),
        rect_of(copied)?,
    )?;
    let bytes = texel_bytes(WORKING_FORMAT, whole()?.pixel_count())?;
    let (readback, _growth) = GrowingBuffer::readback().with_room(device, bytes)?;
    recording.copy_image_to_buffer(destination.resident().image(), &readback, whole_region()?)?;
    let _idle: Commands = recording.finish()?.submit()?.reclaim()?;
    let read = (readback.read(0, bytes)).map_err(lavashell_vulkan::Error::from)?;
    let (read, _partial_texel) = read.as_chunks::<{ size_of::<[u16; 4]>() }>();
    Ok(read.iter().map(|texel| bytemuck::cast(*texel)).collect())
}

fn assert_copy_keeps_the_destination_around_the_rectangle(
    (device, messenger): (Arc<Device>, DebugMessenger),
) -> Result<(), DeviceTestFailure> {
    let copied = copied();
    let drawn = copied_texels(&device, &copied)?;
    let differing: Vec<(u32, u32)> = (whole()?.pixels())
        .zip(drawn.iter().zip(&expected(&copied)?))
        .filter(|(_, (drawn, expected))| drawn != expected)
        .map(|(at, _)| at)
        .collect();
    assert_eq!(differing, Vec::new());
    assert_eq!(messenger.errors(), Vec::<String>::new());
    Ok(())
}

#[test]
fn a_copy_writes_the_source_inside_its_rectangle_and_keeps_the_destination_around_it()
-> Result<(), DeviceTestFailure> {
    assert_copy_keeps_the_destination_around_the_rectangle(lavashell_vulkan::open_test_device(
        Features::default(),
    )?)
}

#[test]
fn a_copy_over_render_areas_forced_to_32_by_16_tiles_keeps_the_destination_around_its_rectangle()
-> Result<(), DeviceTestFailure> {
    let forced = RenderAreaGranularity {
        width: NonZeroU32::try_from(32)?,
        height: NonZeroU32::try_from(16)?,
    };
    assert_copy_keeps_the_destination_around_the_rectangle(
        lavashell_vulkan::open_test_device_with_forced_render_area_granularity(
            Features::default(),
            forced,
        )?,
    )
}

#[test]
fn a_copy_from_a_source_smaller_than_its_rectangle_fails_and_leaves_the_recording_submittable()
-> Result<(), DeviceTestFailure> {
    let (device, messenger) = lavashell_vulkan::open_test_device(Features::default())?;
    let pipelines = copy_pipelines(&device)?;
    let source = target(&device, &pipelines, 32, 32)?;
    let destination = target(&device, &pipelines, WIDTH, HEIGHT)?;
    let mut sets = one_copy_source_set(&pipelines)?;
    let mut copy = CopyPass {
        pipeline: pipelines.pipeline(PipelineKey::Copy)?,
        sets: &mut sets,
    };
    let area = rect_of(&copied())?;
    let mut recording = Commands::new(&device)?.record()?;
    recording.track_resident(source.resident())?;
    recording.track_resident(destination.resident())?;
    let copied = copy.record(&mut recording, source.target(), destination.target(), area);
    assert!(
        matches!(
            copied,
            Err(VulkanDrawError::CopyOutsideSource {
                area: refused,
                source_extent: vk::Extent2D {
                    width: 32,
                    height: 32
                },
            }) if refused == area
        ),
        "{copied:?}"
    );
    let _idle: Commands = recording.finish()?.submit()?.reclaim()?;
    assert_eq!(messenger.errors(), Vec::<String>::new());
    Ok(())
}
