// SPDX-License-Identifier: GPL-3.0-only
use crate::HeadlessPresentation;
use crate::state::RendererState;
use crate::state::tests::{
    RecordedEvents, RecordingControl, attach_recording, frame, registered, scene, setup, surface,
};
use crate::test_error::TestError;
use lavashell_core::prelude::{
    DpExt, DrawCommand, Image, PixelFormat, PixelSize, Rect, SceneSnapshot,
};
use lavashell_core::surface::SurfaceState;
use lavashell_platform::{
    CacheDirectory, CacheFile, CacheFileError, CacheFileName, RendererSetup, SurfaceRenderer,
};
use lavashell_test_fixtures::tree_with_leaf;
use std::os::unix::fs::MetadataExt;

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
    let shown = DrawCommand::Image {
        image,
        destination: whole,
        frame: whole,
    };
    Ok(tree_with_leaf([shown])?.snapshot())
}

fn written_cache(file: &CacheFile) -> Result<(Vec<u8>, u64), TestError> {
    let bytes = file
        .read()?
        .ok_or(TestError::Missing("a written pipeline cache"))?;
    Ok((bytes, std::fs::metadata(file.path())?.ino()))
}

fn wait_until_written(state: &RendererState<RecordingControl>) -> Result<(), TestError> {
    let persisted =
        (state.pipeline_cache.as_ref()).ok_or(TestError::Missing("a persisted pipeline cache"))?;
    Ok(persisted.writer.wait_until_written()?)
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
    wait_until_written(&state)?;
    let (written, file_written) = written_cache(&file)?;
    assert_eq!(written.get(16..32), Some(cache_uuid.as_slice()));
    draw_one_frame(&mut state)?;
    wait_until_written(&state)?;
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
    let cache_uuid = state.gpu.device().physical_device().pipeline_cache_uuid();
    draw_one_frame(&mut state)?;
    draw_one_frame(&mut state)?;
    wait_until_written(&state)?;
    assert!(file.read().is_err());
    std::fs::remove_file(&blocker)?;
    draw_one_frame(&mut state)?;
    wait_until_written(&state)?;
    assert_eq!(file.read()?, None);
    draw_frame_of(&mut state, &image_scene()?)?;
    wait_until_written(&state)?;
    let (written, _file) = written_cache(&file)?;
    assert_eq!(written.get(16..32), Some(cache_uuid.as_slice()));
    drop(state);
    Ok(())
}

#[test]
fn a_renderer_that_failed_to_write_the_cache_writes_it_when_it_stops() -> Result<(), TestError> {
    let directory = tempfile::tempdir()?;
    let (cache, blocker) = blocked_cache_directory(&directory)?;
    let file = pipeline_cache_of(&cache);
    let mut state = started(&setup_with(&cache))?;
    let cache_uuid = state.gpu.device().physical_device().pipeline_cache_uuid();
    draw_one_frame(&mut state)?;
    wait_until_written(&state)?;
    assert!(file.read().is_err());
    std::fs::remove_file(&blocker)?;
    drop(state);
    let (written, _file) = written_cache(&file)?;
    assert_eq!(written.get(16..32), Some(cache_uuid.as_slice()));
    Ok(())
}
