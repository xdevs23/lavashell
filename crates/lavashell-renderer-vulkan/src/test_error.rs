// SPDX-License-Identifier: GPL-3.0-only

use crate::{CommitError, DrawError, Error, StartError, StateError};
use lavashell_core::prelude::NumberError;
use lavashell_core::retained::UnbalancedRestore;
use lavashell_core::scene::tree::ApplyError;
use lavashell_renderer::DrawFailure;
use std::convert::Infallible;
use std::num::TryFromIntError;

#[derive(Debug, thiserror::Error)]
pub(crate) enum TestError {
    #[error(transparent)]
    VulkanRenderer(#[from] Error),
    #[error(transparent)]
    Renderer(#[from] lavashell_renderer::Error),
    #[error(transparent)]
    SelectBackend(#[from] lavashell_store::SelectionError<lavashell_draw::DrawError>),
    #[error(transparent)]
    RendererTest(#[from] lavashell_renderer::test_error::TestError),
    #[error(transparent)]
    State(#[from] StateError),
    #[error(transparent)]
    StateDraw(#[from] DrawError<Infallible>),
    #[error(transparent)]
    StartWithStreams(#[from] StartError<Error>),
    #[error(transparent)]
    StreamsDraw(#[from] DrawError<Infallible, Error>),
    #[error(transparent)]
    StateCommit(#[from] CommitError<Infallible>),
    #[error(transparent)]
    DrawFailure(#[from] DrawFailure),
    #[error(transparent)]
    Scene(#[from] ApplyError),
    #[error(transparent)]
    Packet(#[from] UnbalancedRestore),
    #[error(transparent)]
    Vulkan(#[from] lavashell_vulkan::Error),
    #[error(transparent)]
    Draw(#[from] lavashell_draw::DrawError),
    #[error(transparent)]
    PixelImage(#[from] lavashell_core::prelude::PixelImageError),
    #[error(transparent)]
    ImageFile(#[from] lavashell_draw_image::ImageFileError),
    #[error(transparent)]
    Buffer(#[from] lavashell_vulkan::BufferError),
    #[error(transparent)]
    Number(#[from] NumberError),
    #[error("a number does not fit in the integer type")]
    Integer(#[from] TryFromIntError),
    #[error("the result does not contain {0}")]
    Missing(&'static str),
    #[error(transparent)]
    PlanReference(#[from] lavashell_renderer::FramePlanError<Infallible>),
    #[error(transparent)]
    Io(#[from] std::io::Error),
    #[error(transparent)]
    PipelineCacheFile(#[from] lavashell_platform::PipelineCacheFileError),
    #[error(transparent)]
    PipelineCacheWriter(#[from] lavashell_platform::PipelineCacheWriterStopped),
    #[error(transparent)]
    Points(#[from] lavashell_core::shape::PointsError),
    #[error(transparent)]
    Outline(#[from] lavashell_renderer::OutlineError),
    #[error(transparent)]
    Frame(#[from] lavashell_test_fixtures::FrameFailure),
    #[error("the importer rejected a test buffer: {0}")]
    Rejected(lavashell_renderer::StreamRejection),
}
