// SPDX-License-Identifier: GPL-3.0-only
use super::{CacheFileWriter, CacheFileWriterStopped};
use crate::{CacheDirectory, CacheFile, CacheFileError, CacheFileName};
use lavashell_actor::{JoinError, SpawnError};
use std::convert::Infallible;
use std::os::unix::fs::MetadataExt;
use std::path::PathBuf;
use std::sync::mpsc::{self, Receiver};

#[derive(Debug, thiserror::Error)]
enum TestError {
    #[error(transparent)]
    File(#[from] CacheFileError),
    #[error(transparent)]
    Directory(#[from] std::io::Error),
    #[error(transparent)]
    Start(#[from] SpawnError<Infallible>),
    #[error(transparent)]
    Stopped(#[from] CacheFileWriterStopped),
    #[error(transparent)]
    Stop(#[from] JoinError<Infallible>),
    #[error("the writer stopped before it reported a failed write")]
    NoFailureReported(#[from] mpsc::RecvError),
}

fn writer_reporting_failures(
    file: &CacheFile,
    on_disk: Option<Vec<u8>>,
) -> Result<(CacheFileWriter, Receiver<CacheFileError>), TestError> {
    let (failed, failures) = mpsc::channel();
    let writer = CacheFileWriter::start(file.clone(), on_disk, move |failure| {
        let _test_gone_needs_no_failure = failed.send(failure);
    })?;
    Ok((writer, failures))
}

fn blocked_cache_file(directory: &tempfile::TempDir) -> Result<(CacheFile, PathBuf), TestError> {
    let blocker = directory.path().join("cache");
    std::fs::write(&blocker, b"a file where the cache directory belongs")?;
    let file = CacheDirectory::in_directory(blocker.clone()).file(CacheFileName::PipelineCache);
    Ok((file, blocker))
}

#[test]
fn a_stopped_writer_leaves_the_latest_of_several_replacements_on_disk() -> Result<(), TestError> {
    let directory = tempfile::tempdir()?;
    let file = CacheDirectory::in_directory(directory.path().to_path_buf())
        .file(CacheFileName::PipelineCache);
    let (mut writer, failures) = writer_reporting_failures(&file, None)?;
    for bytes in [vec![1], vec![2, 2], vec![3, 3, 3]] {
        writer.replace(bytes)?;
    }
    writer.stop()?;
    assert_eq!(file.read()?, Some(vec![3, 3, 3]));
    assert_eq!(std::fs::read_dir(directory.path())?.count(), 1);
    assert_eq!(failures.iter().count(), 0);
    Ok(())
}

#[test]
fn a_writer_leaves_the_file_alone_when_it_already_holds_the_bytes() -> Result<(), TestError> {
    let directory = tempfile::tempdir()?;
    let file = CacheDirectory::in_directory(directory.path().to_path_buf())
        .file(CacheFileName::PipelineCache);
    file.replace(&[1, 2])?;
    let first_file = std::fs::metadata(file.path())?.ino();
    let (mut unchanged_writer, unchanged_failures) =
        writer_reporting_failures(&file, Some(vec![1, 2]))?;
    unchanged_writer.replace(vec![1, 2])?;
    unchanged_writer.stop()?;
    assert_eq!(std::fs::metadata(file.path())?.ino(), first_file);
    let (mut changing_writer, changing_failures) =
        writer_reporting_failures(&file, Some(vec![1, 2]))?;
    changing_writer.replace(vec![3])?;
    changing_writer.stop()?;
    assert_ne!(std::fs::metadata(file.path())?.ino(), first_file);
    assert_eq!(file.read()?, Some(vec![3]));
    assert_eq!(
        unchanged_failures.iter().count() + changing_failures.iter().count(),
        0
    );
    Ok(())
}

#[test]
fn a_writer_reports_a_failed_write_and_writes_the_bytes_again_when_it_stops()
-> Result<(), TestError> {
    let directory = tempfile::tempdir()?;
    let (file, blocker) = blocked_cache_file(&directory)?;
    let (mut writer, failures) = writer_reporting_failures(&file, None)?;
    writer.replace(vec![4, 5])?;
    let first_failure = failures.recv()?;
    std::fs::remove_file(&blocker)?;
    writer.stop()?;
    assert_eq!(file.read()?, Some(vec![4, 5]));
    assert!(matches!(first_failure, CacheFileError::Write { .. }));
    assert_eq!(failures.iter().count(), 0);
    Ok(())
}

#[test]
fn a_last_write_that_fails_at_stop_is_tried_and_reported_once() -> Result<(), TestError> {
    let directory = tempfile::tempdir()?;
    let (file, _blocker) = blocked_cache_file(&directory)?;
    let (mut writer, failures) = writer_reporting_failures(&file, None)?;
    writer.replace_and_stop(vec![6, 7])?;
    let reported: Vec<_> = failures.iter().collect();
    assert!(matches!(
        reported.as_slice(),
        [CacheFileError::Write { .. }]
    ));
    Ok(())
}

#[test]
fn a_last_write_given_at_stop_supersedes_an_earlier_failed_write() -> Result<(), TestError> {
    let directory = tempfile::tempdir()?;
    let (file, blocker) = blocked_cache_file(&directory)?;
    let (mut writer, failures) = writer_reporting_failures(&file, None)?;
    writer.replace(vec![4, 5])?;
    let first_failure = failures.recv()?;
    std::fs::remove_file(&blocker)?;
    writer.replace_and_stop(vec![6, 7])?;
    assert_eq!(file.read()?, Some(vec![6, 7]));
    assert!(matches!(first_failure, CacheFileError::Write { .. }));
    assert_eq!(failures.iter().count(), 0);
    Ok(())
}

#[test]
fn a_dropped_writer_finishes_its_replacement_before_the_drop_returns() -> Result<(), TestError> {
    let directory = tempfile::tempdir()?;
    let file = CacheDirectory::in_directory(directory.path().to_path_buf())
        .file(CacheFileName::PipelineCache);
    let (writer, _failures) = writer_reporting_failures(&file, None)?;
    writer.replace(vec![6])?;
    drop(writer);
    assert_eq!(file.read()?, Some(vec![6]));
    Ok(())
}

#[test]
fn writers_of_two_named_files_in_one_directory_each_leave_their_own_bytes() -> Result<(), TestError>
{
    let directory = tempfile::tempdir()?;
    let cache = CacheDirectory::in_directory(directory.path().to_path_buf());
    let pipelines = cache.file(CacheFileName::PipelineCache);
    let calibration = cache.file(CacheFileName::ShaderCalibration);
    let (mut pipeline_writer, pipeline_failures) = writer_reporting_failures(&pipelines, None)?;
    let (mut calibration_writer, calibration_failures) =
        writer_reporting_failures(&calibration, None)?;
    pipeline_writer.replace(vec![7; 9])?;
    calibration_writer.replace(vec![4, 2])?;
    pipeline_writer.stop()?;
    calibration_writer.stop()?;
    assert_eq!(pipelines.read()?, Some(vec![7; 9]));
    assert_eq!(calibration.read()?, Some(vec![4, 2]));
    assert_ne!(pipelines.path(), calibration.path());
    assert_eq!(std::fs::read_dir(directory.path())?.count(), 2);
    assert_eq!(
        pipeline_failures.iter().count() + calibration_failures.iter().count(),
        0
    );
    Ok(())
}
