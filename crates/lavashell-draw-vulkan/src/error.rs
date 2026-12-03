// SPDX-License-Identifier: GPL-3.0-only
use crate::BACKEND_NAME;
use crate::programs::ShaderProgram;
use ash::vk;
use lavashell_draw::{
    AtlasFormat, DrawError, ExternalImageId, GlyphAtlasFull, ImageId, ProgramRegisteredTwice,
    TimingLabel,
};
use lavashell_error_chain::erased_failure::ErasedFailure;
use lavashell_error_chain::next_step::{NamesNextStep, NextStep};
use lavashell_ids::IdsExhausted;
use lavashell_vulkan::{ColorFormat, ExternalSampling, ImageFormat, PipelineError};
use std::num::TryFromIntError;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BackendStep {
    CreatePipelines,
    CreateSurfaceImages,
    ReadMemoryBudget,
    UploadFrameData,
    BindFrameData,
    RecordFrame,
    GenerateImageLevels,
    SubmitFrame,
    WaitForFrame,
    ReadBackPixels,
    TimePasses,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CountedValue {
    FrameDataWords,
    BufferBytes,
    DescriptorSets,
    InstanceCount,
    RecordEntries,
    BlurLevels,
    PixelCoordinate,
    DrawnPixelCells,
    TimedSpans,
}

#[derive(Debug, thiserror::Error)]
pub enum VulkanDrawError {
    #[error("a Vulkan call failed in the backend step {step:?}")]
    Vulkan {
        step: BackendStep,
        #[source]
        source: lavashell_vulkan::Error,
    },
    #[error("cannot read the programs registered for drawing")]
    ReadPrograms(#[source] ProgramRegisteredTwice),
    #[error("the {program:?} program does not parse as WGSL")]
    ParseProgram {
        program: ShaderProgram,
        #[source]
        source: Box<naga::front::wgsl::ParseError>,
    },
    #[error(
        "Vulkan could not create a shader module for the {entry_point} entry point of the {program:?} program"
    )]
    CompileProgram {
        program: ShaderProgram,
        entry_point: &'static str,
        #[source]
        source: lavashell_vulkan::Error,
    },
    #[error(
        "the {entry_point} entry point of the {program:?} program was not checked when the backend started"
    )]
    UncheckedEntryPoint {
        program: ShaderProgram,
        entry_point: &'static str,
    },
    #[error(
        "the {entry_point} entry point of the {program:?} program does not fit the pipeline layout it is drawn with"
    )]
    ProgramInterface {
        program: ShaderProgram,
        entry_point: &'static str,
        #[source]
        source: PipelineError,
    },
    #[error("{value:?} is outside the integer range Vulkan uses")]
    OutOfRange {
        value: CountedValue,
        #[source]
        source: TryFromIntError,
    },
    #[error("the frame blurs, but its surface does not have blur scratch images")]
    BlurWithoutScratch,
    #[error(
        "the frame reads what lies below a layer, but its surface does not have an image to compose it in"
    )]
    ReadWithoutView,
    #[error(
        "the frame reads its destination, but its surface does not have an image to copy it into"
    )]
    ReadWithoutCopy,
    #[error("the copied area {area:?} does not fit in the source image of {source_extent:?}")]
    CopyOutsideSource {
        area: vk::Rect2D,
        source_extent: vk::Extent2D,
    },
    #[error("{value:?} is larger than the backend can count")]
    TooLarge { value: CountedValue },
    #[error(
        "the render target has the format {format:?} in the color space {color_space:?}, which the backend has no output encoding for on this device"
    )]
    RenderTargetFormat {
        format: ImageFormat,
        color_space: vk::ColorSpaceKHR,
    },
    #[error(transparent)]
    GlyphAtlasFull(#[from] GlyphAtlasFull),
    #[error("a draw samples the {format:?} atlas page {page}, which the surface does not hold")]
    AtlasPageNotHeld { format: AtlasFormat, page: usize },
    #[error("a draw samples the image {image:?}, which the frame does not hold")]
    ImageNotHeld { image: ImageId },
    #[error("a draw samples the external image {image:?}, which the frame did not bind")]
    ExternalImageNotHeld { image: ExternalImageId },
    #[error(
        "a draw samples an external image through {sampling:?}, which the frame did not prepare"
    )]
    ExternalSamplingNotPrepared { sampling: ExternalSampling },
    #[error("a draw binds more distinct texture sets of one layout than the frame reserved")]
    UnreservedTextureSet,
    #[error(
        "a draw uses the pipeline of the {entry_point} entry point of the {program:?} program, which the frame did not prepare"
    )]
    PipelineNotPrepared {
        program: ShaderProgram,
        entry_point: &'static str,
    },
    #[error("the frame did not stamp both edges of its {label:?} pass")]
    UnstampedPass { label: TimingLabel },
    #[error(
        "the staged bytes cannot hold the {format:?} texels as the texel type the caller writes"
    )]
    StagedTexelLayout { format: ColorFormat },
    #[error("the thread that releases the generated levels of an image did not start")]
    SpawnLevelRelease(#[source] std::io::Error),
    #[error("every id of a drawn frame is used")]
    NumberFrame(#[source] IdsExhausted),
    #[error("the shader constant {name} is outside the range of a 32-bit float")]
    ShaderConstant {
        name: &'static str,
        #[source]
        source: DrawError,
    },
}

impl VulkanDrawError {
    pub(crate) fn at<E: Into<lavashell_vulkan::Error>>(step: BackendStep) -> impl Fn(E) -> Self {
        move |source| Self::Vulkan {
            step,
            source: source.into(),
        }
    }

    pub(crate) const fn compile(
        program: ShaderProgram,
        entry_point: &'static str,
    ) -> impl Fn(lavashell_vulkan::Error) -> Self {
        move |source| Self::CompileProgram {
            program,
            entry_point,
            source,
        }
    }

    pub(crate) fn range(value: CountedValue) -> impl Fn(TryFromIntError) -> Self {
        move |source| Self::OutOfRange { value, source }
    }
}

impl NamesNextStep for VulkanDrawError {
    fn next_step(&self) -> NextStep {
        match self {
            Self::Vulkan { source, .. } | Self::CompileProgram { source, .. } => source.next_step(),
            Self::GlyphAtlasFull(full) => full.next_step(),
            Self::ReadPrograms(failure) => failure.next_step(),
            Self::ParseProgram { .. }
            | Self::UncheckedEntryPoint { .. }
            | Self::ProgramInterface { .. }
            | Self::OutOfRange { .. }
            | Self::TooLarge { .. }
            | Self::BlurWithoutScratch
            | Self::ReadWithoutView
            | Self::ReadWithoutCopy
            | Self::CopyOutsideSource { .. }
            | Self::RenderTargetFormat { .. }
            | Self::AtlasPageNotHeld { .. }
            | Self::ImageNotHeld { .. }
            | Self::ExternalImageNotHeld { .. }
            | Self::ExternalSamplingNotPrepared { .. }
            | Self::UnreservedTextureSet
            | Self::PipelineNotPrepared { .. }
            | Self::UnstampedPass { .. }
            | Self::StagedTexelLayout { .. }
            | Self::SpawnLevelRelease(_)
            | Self::NumberFrame(_)
            | Self::ShaderConstant { .. } => NextStep::ReportTheFailure,
        }
    }
}

impl From<VulkanDrawError> for DrawError {
    fn from(failure: VulkanDrawError) -> Self {
        Self::BackendFailed {
            backend: BACKEND_NAME,
            failure: ErasedFailure::of(failure),
        }
    }
}
