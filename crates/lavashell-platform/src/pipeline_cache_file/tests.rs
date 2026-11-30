// SPDX-License-Identifier: GPL-3.0-only
use super::{PipelineCacheFile, PipelineCacheFileError, user_cache_directory};
use std::ffi::OsString;
use std::path::PathBuf;

#[derive(Debug, thiserror::Error)]
enum TestError {
    #[error(transparent)]
    File(#[from] PipelineCacheFileError),
    #[error(transparent)]
    Directory(#[from] std::io::Error),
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
