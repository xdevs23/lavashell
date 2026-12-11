// SPDX-License-Identifier: GPL-3.0-only
use super::StoredShaderCalibration;
use crate::test_cache_store::MemoryCacheStore;
use crate::test_error::TestError;
use lavashell_platform::{CacheEntry, CacheSlot};
use lavashell_vulkan::OfferedShaderCalibration;

fn calibration_slot() -> CacheSlot {
    MemoryCacheStore::shared()
        .storage()
        .slot(CacheEntry::ShaderCalibration)
}

fn offered_from(slot: &CacheSlot) -> (StoredShaderCalibration, OfferedShaderCalibration) {
    let stored = StoredShaderCalibration::read(slot.clone());
    let mut offered = OfferedShaderCalibration::default();
    stored.offer(&mut offered);
    (stored, offered)
}

#[test]
fn a_stored_calibration_is_offered_to_the_draw_backend() -> Result<(), TestError> {
    let slot = calibration_slot();
    slot.replace(b"an earlier calibration")?;
    let (_stored, offered) = offered_from(&slot);
    assert_eq!(offered.stored(), Some(b"an earlier calibration".as_slice()));
    Ok(())
}

#[test]
fn a_missing_calibration_entry_offers_no_calibration() {
    let (_stored, offered) = offered_from(&calibration_slot());
    assert_eq!(offered.stored(), None);
}

#[test]
fn a_calibration_measured_before_a_frame_replaces_the_stored_one() -> Result<(), TestError> {
    let slot = calibration_slot();
    slot.replace(b"an earlier calibration")?;
    let (stored, offered) = offered_from(&slot);
    let persisted = stored
        .open(&offered)
        .ok_or(TestError::Missing("a persisted shader calibration"))?;
    offered.measured().publish(b"a new calibration".to_vec());
    persisted.flush();
    assert_eq!(offered.measured().take(), None);
    drop(persisted);
    assert_eq!(slot.read()?, Some(b"a new calibration".to_vec()));
    Ok(())
}

#[test]
fn a_calibration_measured_after_the_last_frame_is_written_when_the_renderer_stops()
-> Result<(), TestError> {
    let slot = calibration_slot();
    let (stored, offered) = offered_from(&slot);
    let persisted = stored
        .open(&offered)
        .ok_or(TestError::Missing("a persisted shader calibration"))?;
    offered.measured().publish(b"a new calibration".to_vec());
    drop(persisted);
    assert_eq!(slot.read()?, Some(b"a new calibration".to_vec()));
    Ok(())
}

#[test]
fn a_renderer_that_measured_nothing_keeps_the_stored_calibration() -> Result<(), TestError> {
    let slot = calibration_slot();
    slot.replace(b"an earlier calibration")?;
    let (stored, offered) = offered_from(&slot);
    drop(stored.open(&offered));
    assert_eq!(slot.read()?, Some(b"an earlier calibration".to_vec()));
    Ok(())
}
