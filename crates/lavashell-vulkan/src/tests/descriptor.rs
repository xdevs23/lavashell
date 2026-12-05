// SPDX-License-Identifier: GPL-3.0-only
use super::buffer::host_buffer;
use super::copy::{GREEN, RED, read_back, unorm};
use super::render_pass::{BLUE, bytes_of, fixture};
use super::*;
use std::num::NonZeroU32;

#[test]
fn a_set_layout_fails_for_a_binding_declared_twice() -> Result<(), TestError> {
    let fixture = fixture()?;
    let created = fixture.set_layout(&[(0, DescriptorKind::Sampler), (0, DescriptorKind::Sampler)]);
    assert!(matches!(
        created,
        Err(TestError::Descriptor(DescriptorError::DuplicateBinding(0)))
    ));
    Ok(())
}

#[test]
fn a_set_write_fails_for_a_kind_that_the_binding_does_not_declare() -> Result<(), TestError> {
    let fixture = fixture()?;
    let layout = fixture.storage_layout()?;
    let mut set = DescriptorPool::new(&layout, NonZeroU32::MIN)?.allocate()?;
    let written = set.write_sampler(0, &Sampler::linear_clamp(&fixture.device)?);
    assert!(matches!(
        written,
        Err(Error::Descriptor(DescriptorError::Binding {
            binding: 0,
            kind: DescriptorKind::Sampler,
        }))
    ));
    Ok(())
}

#[test]
fn a_pool_of_one_set_allocates_again_after_each_set_drops() -> Result<(), TestError> {
    let fixture = fixture()?;
    let pool = DescriptorPool::new(&fixture.storage_layout()?, NonZeroU32::MIN)?;
    for _ in 0..3 {
        drop(pool.allocate()?);
    }
    Ok(())
}

#[test]
fn a_storage_write_binds_the_whole_buffer_so_its_runtime_array_ends_at_the_last_element()
-> Result<(), TestError> {
    let fixture = fixture()?;
    let layout = fixture.set_layout(&[(3, DescriptorKind::StorageBuffer)])?;
    let pipeline = fixture.pipeline(
        &fixture.pass,
        vec![layout.clone()],
        Vec::new(),
        "last_color",
    )?;
    let colors = [RED, GREEN, BLUE].map(unorm).into_iter().flat_map(bytes_of);
    let colors: Vec<u8> = colors.collect();
    let uses = BufferUses::new([BufferUse::Storage]);
    let size = u64::try_from(colors.len()).map_err(TestError::ContentsLength)?;
    let stored = host_buffer(&fixture.device, size, uses, BufferMemoryKind::HostUpload)?;
    stored.write(0, &colors)?;
    let mut set = DescriptorPool::new(&layout, NonZeroU32::MIN)?.allocate()?;
    set.write_storage_buffer(3, &stored)?;
    let set = Arc::new(set);
    let mut recording = Commands::new(&fixture.device)?.record()?;
    recording.discard(&fixture.image, vk::ImageLayout::GENERAL)?;
    recording.record_cleared_render_pass(&fixture.framebuffer, unorm(GREEN), |drawing| {
        drawing.bind_pipeline(&pipeline)?;
        drawing.bind_descriptor_sets(&[&set])?;
        drawing.draw(6, 1, 0)
    })?;
    let expected = [BLUE.repeat(8), GREEN.repeat(8)].concat();
    assert_eq!(read_back(recording, &fixture.image)?, expected);
    Ok(())
}
