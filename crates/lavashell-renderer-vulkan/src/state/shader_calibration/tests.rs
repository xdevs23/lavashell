// SPDX-License-Identifier: GPL-3.0-only
use super::StoredShaderCalibration;
use crate::test_error::TestError;
use lavashell_platform::{CacheDirectory, CacheFile, CacheFileName};
use lavashell_vulkan::OfferedShaderCalibration;

fn calibration_file_in(directory: &tempfile::TempDir) -> CacheFile {
    CacheDirectory::in_directory(directory.path().to_path_buf())
        .file(CacheFileName::ShaderCalibration)
}

fn offered_from(file: &CacheFile) -> (StoredShaderCalibration, OfferedShaderCalibration) {
    let stored = StoredShaderCalibration::read(file.clone());
    let mut offered = OfferedShaderCalibration::default();
    stored.offer(&mut offered);
    (stored, offered)
}

#[test]
fn a_stored_calibration_is_offered_to_the_draw_backend() -> Result<(), TestError> {
    let directory = tempfile::tempdir()?;
    let file = calibration_file_in(&directory);
    file.replace(b"an earlier calibration")?;
    let (_stored, offered) = offered_from(&file);
    assert_eq!(offered.stored(), Some(b"an earlier calibration".as_slice()));
    Ok(())
}

#[test]
fn a_missing_calibration_file_offers_no_calibration() -> Result<(), TestError> {
    let directory = tempfile::tempdir()?;
    let (_stored, offered) = offered_from(&calibration_file_in(&directory));
    assert_eq!(offered.stored(), None);
    Ok(())
}

#[test]
fn a_calibration_measured_before_a_frame_replaces_the_stored_one() -> Result<(), TestError> {
    let directory = tempfile::tempdir()?;
    let file = calibration_file_in(&directory);
    file.replace(b"an earlier calibration")?;
    let (stored, offered) = offered_from(&file);
    let persisted = stored
        .open(&offered)
        .ok_or(TestError::Missing("a persisted shader calibration"))?;
    offered.measured().publish(b"a new calibration".to_vec());
    persisted.flush();
    assert_eq!(offered.measured().take(), None);
    drop(persisted);
    assert_eq!(file.read()?, Some(b"a new calibration".to_vec()));
    Ok(())
}

#[test]
fn a_calibration_measured_after_the_last_frame_is_written_when_the_renderer_stops()
-> Result<(), TestError> {
    let directory = tempfile::tempdir()?;
    let file = calibration_file_in(&directory);
    let (stored, offered) = offered_from(&file);
    let persisted = stored
        .open(&offered)
        .ok_or(TestError::Missing("a persisted shader calibration"))?;
    offered.measured().publish(b"a new calibration".to_vec());
    drop(persisted);
    assert_eq!(file.read()?, Some(b"a new calibration".to_vec()));
    Ok(())
}

#[test]
fn a_renderer_that_measured_nothing_keeps_the_stored_calibration() -> Result<(), TestError> {
    let directory = tempfile::tempdir()?;
    let file = calibration_file_in(&directory);
    file.replace(b"an earlier calibration")?;
    let (stored, offered) = offered_from(&file);
    drop(stored.open(&offered));
    assert_eq!(file.read()?, Some(b"an earlier calibration".to_vec()));
    Ok(())
}
