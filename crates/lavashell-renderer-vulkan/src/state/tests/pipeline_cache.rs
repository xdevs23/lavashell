// SPDX-License-Identifier: GPL-3.0-only
use super::{RecordingControl, registered, setup};
use crate::HeadlessPresentation;
use crate::state::RendererState;
use crate::test_error::TestError;
use lavashell_platform::{PipelineCacheFile, RendererSetup};

fn started_and_stopped(setup: &RendererSetup) -> Result<[u8; 16], TestError> {
    let state: RendererState<RecordingControl> =
        RendererState::new(&HeadlessPresentation::with_surfaces(), &registered(), setup)?;
    let cache_uuid = state.gpu.device().physical_device().pipeline_cache_uuid();
    drop(state);
    Ok(cache_uuid)
}

#[test]
fn a_stopped_renderer_leaves_its_pipeline_cache_in_the_file_of_its_setup() -> Result<(), TestError>
{
    let directory = tempfile::tempdir()?;
    let file = PipelineCacheFile::in_directory(directory.path().join("cache"));
    let setup = RendererSetup {
        pipeline_cache: Some(file.clone()),
        ..setup()
    };
    let cache_uuid = started_and_stopped(&setup)?;
    let written = file
        .read()?
        .ok_or(TestError::Missing("a written pipeline cache"))?;
    assert_eq!(written.get(16..32), Some(cache_uuid.as_slice()));
    assert_eq!(started_and_stopped(&setup)?, cache_uuid);
    assert!(file.read()?.is_some());
    Ok(())
}

#[test]
fn a_renderer_starts_over_a_pipeline_cache_file_that_holds_no_cache() -> Result<(), TestError> {
    let directory = tempfile::tempdir()?;
    let file = PipelineCacheFile::in_directory(directory.path().to_path_buf());
    std::fs::write(file.path(), b"no pipeline cache")?;
    let setup = RendererSetup {
        pipeline_cache: Some(file.clone()),
        ..setup()
    };
    let cache_uuid = started_and_stopped(&setup)?;
    let written = file
        .read()?
        .ok_or(TestError::Missing("a written pipeline cache"))?;
    assert_eq!(written.get(16..32), Some(cache_uuid.as_slice()));
    Ok(())
}
