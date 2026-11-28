// SPDX-License-Identifier: GPL-3.0-only
use super::render_pass::fixture;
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
