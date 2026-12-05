// SPDX-License-Identifier: GPL-3.0-only
use crate::RecordingPlatform;
use lavashell::errors::NextStep;
use lavashell::prelude::{ComponentFailure, FontRegistrationError, Role};
use lavashell_core::ui::NodeTag;
use lavashell_core::view::FrameError;
use lavashell_example_support::{ExampleError, ExampleStep};
use lavashell_renderer::Error as RendererError;
use lavashell_runtime::RunError;
use std::fmt;
use std::path::PathBuf;
use std::time::TryFromFloatSecsError;

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error(transparent)]
    Example(#[from] lavashell_example_support::Error),
    #[error(transparent)]
    Keyboard(#[from] lavashell_on_screen_keyboard::Error),
    #[error(transparent)]
    Taskbar(#[from] lavashell_taskbar::Error),
    #[error(transparent)]
    Materials(#[from] lavashell_materials_example::Error),
    #[error(transparent)]
    MusicPlayer(#[from] lavashell_music_player::Error),
    #[error("cannot load the example fonts")]
    Fonts(#[source] FontRegistrationError),
    #[error("cannot create the shaper that measures the text of a view")]
    Shaper(#[source] RendererError),
    #[error("cannot show the frame of the view")]
    Frame(#[source] FrameError),
    #[error("a component of the view failed in a frame")]
    ComponentsFailed(Vec<ComponentFailure>),
    #[error("the view has no control tagged {0:?}")]
    MissingControl(NodeTag),
    #[error("the view shows no {role} named {name}")]
    MissingNode { role: Role, name: String },
    #[error("the keyboard scene does not show a search field")]
    MissingField,
    #[error("the app failed on the test platform")]
    Record(#[source] RunError<RecordingPlatform>),
    #[error("the test platform did not return the recorded frames")]
    NotServed(#[source] lavashell_test_platform::Error),
    #[error("the recording ended with {0} steps left to play")]
    UnplayedSteps(usize),
    #[error("the test platform cannot press the keys of a step")]
    Press(#[source] lavashell_test_platform::Error),
    #[error("the view does not give a delay for the next step")]
    UnreadDelay,
    #[error("cannot create the directory {}", path.display())]
    CreateDirectory {
        path: PathBuf,
        #[source]
        source: std::io::Error,
    },
    #[error("cannot write the capture {}", path.display())]
    WriteCapture {
        path: PathBuf,
        #[source]
        source: std::io::Error,
    },
    #[error("a frame rate of {rate} frames per second is not above zero")]
    FrameRateNotPositive {
        rate: f64,
        #[source]
        source: TryFromFloatSecsError,
    },
    #[error("a frame rate of {rate} frames per second is above one billion")]
    FrameRateAboveOnePerNanosecond { rate: f64 },
    #[error("the window {app_id} did not show a frame")]
    NothingShown { app_id: String },
}

pub enum RecordingStep {
    Example(ExampleStep),
    ChooseWritableCapture,
}

impl From<ExampleStep> for RecordingStep {
    fn from(step: ExampleStep) -> Self {
        Self::Example(step)
    }
}

impl From<NextStep> for RecordingStep {
    fn from(step: NextStep) -> Self {
        Self::Example(step.into())
    }
}

impl fmt::Display for RecordingStep {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Example(step) => step.fmt(formatter),
            Self::ChooseWritableCapture => formatter.write_str(
                "Choose a capture path in a writable directory with free space, then run the \
                 example again.",
            ),
        }
    }
}

impl ExampleError for Error {
    type Step = RecordingStep;

    fn next_step(&self) -> RecordingStep {
        match self {
            Self::Example(error) => error.next_step().into(),
            Self::Keyboard(error) => error.next_step().into(),
            Self::Taskbar(error) => error.next_step().into(),
            Self::Materials(error) => error.next_step().into(),
            Self::MusicPlayer(error) => error.next_step().into(),
            Self::Record(error) => error.next_step().into(),
            Self::Shaper(error) => error.next_step().into(),
            Self::Fonts(_) => ExampleStep::EnterDevelopmentShell.into(),
            Self::FrameRateNotPositive { .. } | Self::FrameRateAboveOnePerNanosecond { .. } => {
                ExampleStep::CorrectOptions.into()
            }
            Self::CreateDirectory { .. } | Self::WriteCapture { .. } => {
                RecordingStep::ChooseWritableCapture
            }
            Self::Frame(_)
            | Self::ComponentsFailed(_)
            | Self::MissingControl(_)
            | Self::MissingNode { .. }
            | Self::NotServed(_)
            | Self::UnplayedSteps(_)
            | Self::Press(_)
            | Self::UnreadDelay
            | Self::MissingField
            | Self::NothingShown { .. } => NextStep::ReportTheFailure.into(),
        }
    }
}
