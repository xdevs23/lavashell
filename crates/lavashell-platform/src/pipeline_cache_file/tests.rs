// SPDX-License-Identifier: GPL-3.0-only
use super::{
    PipelineCacheFile, PipelineCacheFileError, create_unclaimed_partial, user_cache_directory,
};
use std::ffi::OsString;
use std::path::PathBuf;

#[derive(Debug, thiserror::Error)]
enum TestError {
    #[error(transparent)]
    File(#[from] PipelineCacheFileError),
    #[error(transparent)]
    Directory(#[from] std::io::Error),
    #[error("a writing thread panicked")]
    WriterPanicked,
}

#[test]
fn bytes_replaced_into_a_cache_file_read_back_unchanged() -> Result<(), TestError> {
    let directory = tempfile::tempdir()?;
    let file = PipelineCacheFile::in_directory(directory.path().join("nested"));
    assert_eq!(file.read()?, None);
    file.replace(&[1, 2, 3])?;
    file.replace(&[4, 5])?;
    assert_eq!(file.read()?, Some(vec![4, 5]));
    let left = std::fs::read_dir(directory.path().join("nested"))?.count();
    assert_eq!(left, 1);
    Ok(())
}

#[test]
fn concurrent_replacements_in_one_process_leave_one_whole_cache_file() -> Result<(), TestError> {
    let directory = tempfile::tempdir()?;
    let file = PipelineCacheFile::in_directory(directory.path().join("cache"));
    let bodies: Vec<Vec<u8>> = (0..8_u8).map(|writer| vec![writer; 4096]).collect();
    let outcomes = std::thread::scope(|scope| {
        let writers: Vec<_> = (bodies.iter())
            .map(|body| {
                let file = file.clone();
                scope.spawn(move || (0..8).try_for_each(|_| file.replace(body)))
            })
            .collect();
        (writers.into_iter())
            .map(|writer| writer.join().map_err(|_panic| TestError::WriterPanicked))
            .collect::<Result<Vec<_>, _>>()
    })?;
    for outcome in outcomes {
        outcome?;
    }
    let left = std::fs::read_dir(directory.path().join("cache"))?.count();
    assert_eq!(left, 1);
    assert!(file.read()?.is_some_and(|read| bodies.contains(&read)));
    Ok(())
}

#[test]
fn a_partial_file_another_writer_holds_is_skipped_and_left_unchanged() -> Result<(), TestError> {
    let directory = tempfile::tempdir()?;
    let held = directory.path().join("held.partial");
    std::fs::write(&held, b"bytes of another writer")?;
    let free = directory.path().join("free.partial");
    let created = create_unclaimed_partial([held.clone(), free.clone()].into_iter())?;
    assert_eq!(created.map(|partial| partial.path), Some(free));
    assert_eq!(std::fs::read(&held)?, b"bytes of another writer");
    Ok(())
}

#[test]
fn no_partial_file_is_created_once_every_name_is_held() -> Result<(), TestError> {
    let directory = tempfile::tempdir()?;
    let held = directory.path().join("held.partial");
    std::fs::write(&held, b"bytes of another writer")?;
    let created = create_unclaimed_partial([held.clone()].into_iter())?;
    assert!(created.is_none());
    assert_eq!(std::fs::read(&held)?, b"bytes of another writer");
    assert_eq!(std::fs::read_dir(directory.path())?.count(), 1);
    Ok(())
}

#[test]
fn a_cache_file_whose_directory_cannot_be_made_fails_to_write() -> Result<(), TestError> {
    let directory = tempfile::tempdir()?;
    let blocking_file = directory.path().join("taken");
    std::fs::write(&blocking_file, b"not a directory")?;
    let unwritable = PipelineCacheFile::in_directory(blocking_file.join("cache"));
    assert!(matches!(
        unwritable.replace(&[1]),
        Err(PipelineCacheFileError::Write { .. })
    ));
    Ok(())
}

#[test]
fn the_user_cache_lies_in_an_absolute_cache_home_or_else_under_home() {
    let os = |text: &str| Some(OsString::from(text));
    assert_eq!(
        user_cache_directory(os("/var/cache-home"), os("/home/person")),
        Some(PathBuf::from("/var/cache-home"))
    );
    assert_eq!(
        user_cache_directory(os("relative"), os("/home/person")),
        Some(PathBuf::from("/home/person/.cache"))
    );
    assert_eq!(
        user_cache_directory(None, os("/home/person")),
        Some(PathBuf::from("/home/person/.cache"))
    );
    assert_eq!(user_cache_directory(None, os("relative")), None);
    assert_eq!(user_cache_directory(None, None), None);
}
