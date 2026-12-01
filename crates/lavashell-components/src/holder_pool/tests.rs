// SPDX-License-Identifier: GPL-3.0-only
use super::*;
use crate::tests::TestError;

const ROW: ViewTypeId = ViewTypeId(0);

fn bound_holder(
    pool: &HolderPool<&'static str>,
    key: &'static str,
) -> Result<(HolderId, Generation), TestError> {
    let bound = pool.bind(1, vec![(0, key, ROW)], |_| Size::ZERO)?;
    let [item] = bound.as_slice() else {
        return Err(TestError::NothingRecorded("one binding for the item"));
    };
    Ok((item.holder.clone(), item.generation.clone()))
}

#[test]
fn a_holder_rebound_to_another_item_keeps_its_id_and_gets_a_new_generation() -> Result<(), TestError>
{
    let pool = HolderPool::default();
    let (first_holder, first_generation) = bound_holder(&pool, "first")?;
    let (kept_holder, kept_generation) = bound_holder(&pool, "first")?;
    let (second_holder, second_generation) = bound_holder(&pool, "second")?;
    assert_eq!(kept_holder, first_holder);
    assert_eq!(kept_generation, first_generation);
    assert_eq!(second_holder, first_holder);
    assert_ne!(second_generation, first_generation);
    Ok(())
}

#[test]
fn holders_bound_at_once_have_different_ids() -> Result<(), TestError> {
    let pool = HolderPool::default();
    let bound = pool.bind(2, vec![(0, "first", ROW), (1, "second", ROW)], |_| {
        Size::ZERO
    })?;
    let [first, second] = bound.as_slice() else {
        return Err(TestError::NothingRecorded("one binding for each item"));
    };
    assert_ne!(first.holder, second.holder);
    Ok(())
}
