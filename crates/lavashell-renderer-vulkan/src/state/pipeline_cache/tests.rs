// SPDX-License-Identifier: GPL-3.0-only
use super::warn_of_failed_write;
use crate::HeadlessPresentation;
use crate::state::RendererState;
use crate::state::tests::{
    RecordedEvents, RecordingControl, attach_recording, frame, registered, scene, setup, surface,
};
use crate::test_error::TestError;
use lavashell_core::prelude::{
    DpExt, Image, ImageFit, PixelFormat, PixelSize, Rect, SceneSnapshot,
};
use lavashell_core::scene::tree::{Content, ImageLeaf};
use lavashell_core::surface::SurfaceState;
use lavashell_platform::{
    CacheDirectory, CacheFile, CacheFileError, CacheFileName, CacheFileWriter, RendererSetup,
    SurfaceRenderer,
};
use lavashell_test_fixtures::tree_of_leaves;
use std::os::unix::fs::MetadataExt;
use std::sync::mpsc::{self, Receiver};

fn started(setup: &RendererSetup) -> Result<RendererState<RecordingControl>, TestError> {
    let mut state =
        RendererState::new(&HeadlessPresentation::with_surfaces(), &registered(), setup)?;
    attach_recording(&mut state, &RecordedEvents::default())?;
    Ok(state)
}

fn draw_frame_of(
    state: &mut RendererState<RecordingControl>,
    snapshot: &SceneSnapshot,
) -> Result<(), TestError> {
    let _drawn = state.draw(surface()?, frame(1, &SurfaceState::default()), snapshot)?;
    Ok(())
}

fn draw_one_frame(state: &mut RendererState<RecordingControl>) -> Result<(), TestError> {
    draw_frame_of(state, &scene()?)
}

fn image_scene() -> Result<SceneSnapshot, TestError> {
    let image = Image::from_pixels(
        [u8::MAX; 4],
        PixelSize::new(1, 1),
        PixelFormat::StraightSrgbRgba8,
    )?;
    let whole = Rect::new(0.dp(), 0.dp(), 10.dp(), 10.dp());
    let shown = ImageLeaf::fitted(image, whole, ImageFit::Stretch, whole.size());
    Ok(tree_of_leaves([Content::Image(shown)])?.snapshot())
}

fn written_cache(file: &CacheFile) -> Result<(Vec<u8>, u64), TestError> {
    let bytes = file
        .read()?
        .ok_or(TestError::Missing("a written pipeline cache"))?;
    Ok((bytes, std::fs::metadata(file.path())?.ino()))
}

fn persisted_cache(
    state: &mut RendererState<RecordingControl>,
) -> Result<&mut super::PersistedPipelineCache, TestError> {
    (state.pipeline_cache.as_mut()).ok_or(TestError::Missing("a persisted pipeline cache"))
}

fn finish_handed_writes(
    state: &mut RendererState<RecordingControl>,
    file: &CacheFile,
) -> Result<(), TestError> {
    let persisted = persisted_cache(state)?;
    persisted.writer.stop()?;
    persisted.writer = CacheFileWriter::start(file.clone(), file.read()?, warn_of_failed_write)?;
    Ok(())
}

fn report_failed_writes(
    state: &mut RendererState<RecordingControl>,
    file: &CacheFile,
) -> Result<Receiver<CacheFileError>, TestError> {
    let (failed, failures) = mpsc::channel();
    persisted_cache(state)?.writer = CacheFileWriter::start(file.clone(), None, move |failure| {
        let _test_gone_needs_no_failure = failed.send(failure);
    })?;
    Ok(failures)
}

fn pipelines_handed_to_writer(
    state: &mut RendererState<RecordingControl>,
) -> Result<u64, TestError> {
    Ok(persisted_cache(state)?.pipelines_handed_to_writer)
}

fn setup_with(cache: &CacheDirectory) -> RendererSetup {
    RendererSetup {
        cache_directory: Some(cache.clone()),
        ..setup()
    }
}

fn pipeline_cache_of(cache: &CacheDirectory) -> CacheFile {
    cache.file(CacheFileName::PipelineCache)
}

#[test]
fn a_frame_that_builds_pipelines_writes_the_cache_file_while_the_renderer_runs()
-> Result<(), TestError> {
    let directory = tempfile::tempdir()?;
    let cache = CacheDirectory::in_directory(directory.path().join("cache"));
    let file = pipeline_cache_of(&cache);
    let mut state = started(&setup_with(&cache))?;
    let cache_uuid = state.gpu.device().physical_device().pipeline_cache_uuid();
    draw_one_frame(&mut state)?;
    finish_handed_writes(&mut state, &file)?;
    let (written, file_written) = written_cache(&file)?;
    assert_eq!(written.get(16..32), Some(cache_uuid.as_slice()));
    draw_one_frame(&mut state)?;
    finish_handed_writes(&mut state, &file)?;
    let (unchanged, file_after_the_same_frame) = written_cache(&file)?;
    assert_eq!(file_after_the_same_frame, file_written);
    assert_eq!(unchanged, written);
    drop(state);
    Ok(())
}

#[test]
fn a_renderer_that_builds_no_pipeline_writes_no_cache_file() -> Result<(), TestError> {
    let directory = tempfile::tempdir()?;
    let cache = CacheDirectory::in_directory(directory.path().join("cache"));
    let file = pipeline_cache_of(&cache);
    drop(started(&setup_with(&cache))?);
    assert_eq!(file.read()?, None);
    Ok(())
}

#[test]
fn a_renderer_started_over_the_cache_file_of_an_earlier_renderer_keeps_a_cache_of_its_device()
-> Result<(), TestError> {
    let directory = tempfile::tempdir()?;
    let cache = CacheDirectory::in_directory(directory.path().join("cache"));
    let file = pipeline_cache_of(&cache);
    let mut first = started(&setup_with(&cache))?;
    let cache_uuid = first.gpu.device().physical_device().pipeline_cache_uuid();
    draw_one_frame(&mut first)?;
    drop(first);
    let mut second = started(&setup_with(&cache))?;
    draw_one_frame(&mut second)?;
    drop(second);
    let (written, _file) = written_cache(&file)?;
    assert_eq!(written.get(16..32), Some(cache_uuid.as_slice()));
    Ok(())
}

fn assert_started_over(cache: &CacheDirectory) -> Result<(), TestError> {
    let file = pipeline_cache_of(cache);
    let mut state = started(&setup_with(cache))?;
    let cache_uuid = state.gpu.device().physical_device().pipeline_cache_uuid();
    draw_one_frame(&mut state)?;
    drop(state);
    let (written, _file) = written_cache(&file)?;
    assert_eq!(written.get(16..32), Some(cache_uuid.as_slice()));
    Ok(())
}

#[test]
fn a_renderer_starts_over_a_pipeline_cache_file_that_holds_no_cache() -> Result<(), TestError> {
    let directory = tempfile::tempdir()?;
    let cache = CacheDirectory::in_directory(directory.path().to_path_buf());
    let file = pipeline_cache_of(&cache);
    file.replace(b"no pipeline cache")?;
    assert_started_over(&cache)
}

#[test]
fn a_renderer_starts_over_a_corrupted_pipeline_cache_file() -> Result<(), TestError> {
    let directory = tempfile::tempdir()?;
    let cache = CacheDirectory::in_directory(directory.path().to_path_buf());
    let file = pipeline_cache_of(&cache);
    std::fs::write(file.path(), b"no pipeline cache")?;
    assert!(matches!(file.read(), Err(CacheFileError::Corrupted { .. })));
    assert_started_over(&cache)
}

fn blocked_cache_directory(
    directory: &tempfile::TempDir,
) -> Result<(CacheDirectory, std::path::PathBuf), TestError> {
    let blocker = directory.path().join("cache");
    std::fs::write(&blocker, b"a file where the cache directory belongs")?;
    Ok((CacheDirectory::in_directory(blocker.clone()), blocker))
}

#[test]
fn after_a_failed_cache_write_only_a_frame_that_builds_a_pipeline_writes_the_cache_file()
-> Result<(), TestError> {
    let directory = tempfile::tempdir()?;
    let (cache, blocker) = blocked_cache_directory(&directory)?;
    let file = pipeline_cache_of(&cache);
    let mut state = started(&setup_with(&cache))?;
    let failures = report_failed_writes(&mut state, &file)?;
    let cache_uuid = state.gpu.device().physical_device().pipeline_cache_uuid();
    draw_one_frame(&mut state)?;
    draw_one_frame(&mut state)?;
    assert!(matches!(failures.recv()?, CacheFileError::Write { .. }));
    assert!(file.read().is_err());
    std::fs::remove_file(&blocker)?;
    let handed_before_the_same_frame = pipelines_handed_to_writer(&mut state)?;
    draw_one_frame(&mut state)?;
    assert_eq!(
        pipelines_handed_to_writer(&mut state)?,
        handed_before_the_same_frame
    );
    assert_eq!(file.read()?, None);
    draw_frame_of(&mut state, &image_scene()?)?;
    assert!(pipelines_handed_to_writer(&mut state)? > handed_before_the_same_frame);
    finish_handed_writes(&mut state, &file)?;
    let (written, _file) = written_cache(&file)?;
    assert_eq!(written.get(16..32), Some(cache_uuid.as_slice()));
    drop(state);
    assert_eq!(failures.iter().count(), 0);
    Ok(())
}

#[test]
fn a_renderer_that_failed_to_write_the_cache_writes_it_when_it_stops() -> Result<(), TestError> {
    let directory = tempfile::tempdir()?;
    let (cache, blocker) = blocked_cache_directory(&directory)?;
    let file = pipeline_cache_of(&cache);
    let mut state = started(&setup_with(&cache))?;
    let failures = report_failed_writes(&mut state, &file)?;
    let cache_uuid = state.gpu.device().physical_device().pipeline_cache_uuid();
    draw_one_frame(&mut state)?;
    assert!(matches!(failures.recv()?, CacheFileError::Write { .. }));
    assert!(file.read().is_err());
    std::fs::remove_file(&blocker)?;
    drop(state);
    assert_eq!(failures.iter().count(), 0);
    let (written, _file) = written_cache(&file)?;
    assert_eq!(written.get(16..32), Some(cache_uuid.as_slice()));
    Ok(())
}
