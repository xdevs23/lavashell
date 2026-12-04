// SPDX-License-Identifier: GPL-3.0-only
use super::{
    CacheDirectory, CacheFile, CacheFileDefect, CacheFileError, CacheFileName,
    create_unclaimed_partial, user_cache_directory,
};
use lavashell_error_chain::next_step::{NamesNextStep, NextStep};
use std::ffi::OsString;
use std::path::PathBuf;

#[derive(Debug, thiserror::Error)]
enum TestError {
    #[error(transparent)]
    File(#[from] CacheFileError),
    #[error(transparent)]
    Directory(#[from] std::io::Error),
    #[error("a writing thread panicked")]
    WriterPanicked,
}

fn defect_of(file: &CacheFile) -> Option<CacheFileDefect> {
    match file.read() {
        Err(CacheFileError::Corrupted { defect, .. }) => Some(defect),
        _ => None,
    }
}

fn file_holding(directory: &tempfile::TempDir, stored: &[u8]) -> Result<CacheFile, TestError> {
    let file = CacheDirectory::in_directory(directory.path().to_path_buf())
        .file(CacheFileName::PipelineCache);
    std::fs::write(file.path(), stored)?;
    Ok(file)
}

fn sealed(body: &[u8]) -> Result<Vec<u8>, TestError> {
    let directory = tempfile::tempdir()?;
    let file = CacheDirectory::in_directory(directory.path().to_path_buf())
        .file(CacheFileName::PipelineCache);
    file.replace(body)?;
    Ok(std::fs::read(file.path())?)
}

#[test]
fn bytes_replaced_into_a_cache_file_read_back_unchanged() -> Result<(), TestError> {
    let directory = tempfile::tempdir()?;
    let file = CacheDirectory::in_directory(directory.path().join("nested"))
        .file(CacheFileName::PipelineCache);
    assert_eq!(file.read()?, None);
    file.replace(&[1, 2, 3])?;
    file.replace(&[4, 5])?;
    assert_eq!(file.read()?, Some(vec![4, 5]));
    file.replace(&[])?;
    assert_eq!(file.read()?, Some(vec![]));
    let left = std::fs::read_dir(directory.path().join("nested"))?.count();
    assert_eq!(left, 1);
    Ok(())
}

#[test]
fn a_cache_file_with_any_single_bit_flipped_is_read_as_corrupted() -> Result<(), TestError> {
    let stored = sealed(&[0x5A; 12])?;
    let directory = tempfile::tempdir()?;
    for byte in 0..stored.len() {
        for bit in 0..8 {
            let mut flipped = stored.clone();
            if let Some(changed) = flipped.get_mut(byte) {
                *changed ^= 1 << bit;
            }
            let file = file_holding(&directory, &flipped)?;
            assert!(
                defect_of(&file).is_some(),
                "bit {bit} of byte {byte} flipped"
            );
        }
    }
    Ok(())
}

#[test]
fn a_cache_file_with_a_flipped_body_bit_fails_its_checksum() -> Result<(), TestError> {
    let mut stored = sealed(&[1, 2, 3, 4])?;
    if let Some(last) = stored.last_mut() {
        *last ^= 1;
    }
    let directory = tempfile::tempdir()?;
    let file = file_holding(&directory, &stored)?;
    assert!(matches!(
        defect_of(&file),
        Some(CacheFileDefect::ChecksumMismatch { .. })
    ));
    Ok(())
}

#[test]
fn every_cut_short_cache_file_is_read_as_corrupted() -> Result<(), TestError> {
    let stored = sealed(&[7; 9])?;
    let directory = tempfile::tempdir()?;
    for kept in 0..stored.len() {
        let file = file_holding(&directory, stored.get(..kept).unwrap_or_default())?;
        assert!(defect_of(&file).is_some(), "{kept} bytes kept");
    }
    Ok(())
}

#[test]
fn a_cache_file_cut_inside_its_header_or_body_names_where_it_ends() -> Result<(), TestError> {
    let stored = sealed(&[7; 9])?;
    let directory = tempfile::tempdir()?;
    let empty = file_holding(&directory, &[])?;
    assert_eq!(defect_of(&empty), Some(CacheFileDefect::TruncatedHeader));
    let without_last_byte = stored.split_last().map_or(&[][..], |(_, kept)| kept);
    let body_cut = file_holding(&directory, without_last_byte)?;
    assert_eq!(
        defect_of(&body_cut),
        Some(CacheFileDefect::BodyLengthMismatch {
            declared: 9,
            found: 8
        })
    );
    Ok(())
}

#[test]
fn a_cache_file_of_bytes_written_without_a_header_is_read_as_corrupted() -> Result<(), TestError> {
    let directory = tempfile::tempdir()?;
    let file = file_holding(&directory, b"a pipeline cache written without a header")?;
    assert_eq!(defect_of(&file), Some(CacheFileDefect::UnknownSignature));
    Ok(())
}

#[test]
fn a_corrupted_cache_file_asks_for_nothing_because_the_app_rebuilds_it() -> Result<(), TestError> {
    let directory = tempfile::tempdir()?;
    let file = file_holding(&directory, b"a pipeline cache written without a header")?;
    let next_step = file.read().err().map(|failure| failure.next_step());
    assert_eq!(next_step, Some(NextStep::LetTheAppRebuildTheCache));
    Ok(())
}

#[test]
fn concurrent_replacements_in_one_process_leave_one_whole_cache_file() -> Result<(), TestError> {
    let directory = tempfile::tempdir()?;
    let file = CacheDirectory::in_directory(directory.path().join("cache"))
        .file(CacheFileName::PipelineCache);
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
    let unwritable = CacheDirectory::in_directory(blocking_file.join("cache"))
        .file(CacheFileName::PipelineCache);
    assert!(matches!(
        unwritable.replace(&[1]),
        Err(CacheFileError::Write { .. })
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
