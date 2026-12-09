// SPDX-License-Identifier: GPL-3.0-only
use super::host_surface::drags::DragReport;
use super::simulated::Error;
use crate::BufferSizesError;
use crate::accessibility::AccessibleView;
use crate::host::pipes::{DrainError, PipeError};
use crate::host::{AospError, AospHostError, RunEnded};
use crate::native_window::WindowSizeStatus;
use lavashell_actor::Closed;
use lavashell_core::frame::FrameIntervalIsZero;
use lavashell_core::input_method::{OffBoundary, PreeditError};
use lavashell_core::platform::ScrollPhysicsError;
use lavashell_core::retained::UnbalancedRestore;
use lavashell_core::scene::tree::ApplyError;
use lavashell_core::units::NumberError;
use lavashell_draw::DrawError;
use lavashell_ids::IdsExhausted;
use lavashell_platform::{AccessibilityEvent, ClipboardEvent, DragReceiveRefusal};
use lavashell_renderer::{FramePlanError, Latch};
use lavashell_renderer_vulkan::Error as RendererError;
use lavashell_store::SelectionError;
use lavashell_test_draw_reference::PixelBufferError;
use lavashell_test_fixtures::FrameFailure;
use lavashell_test_fixtures::child_test::ChildTestError;
use log::SetLoggerError;
use std::convert::Infallible;
use std::num::TryFromIntError;
use std::sync::mpsc::RecvError;

#[derive(Debug, thiserror::Error)]
pub(crate) enum TestError {
    #[error(transparent)]
    Adapter(#[from] Error),
    #[error("the simulated renderer failed")]
    Renderer(#[from] RendererError),
    #[error("the simulated device is lost")]
    LostDevice(#[source] lavashell_vulkan::Error),
    #[error("no drawing backend registered for the simulated surface could start")]
    SelectDrawBackend(#[source] SelectionError<DrawError>),
    #[error("the simulated surface has no valid extent")]
    SurfaceExtent(#[source] DrawError),
    #[error("a frame of the simulated surface could not be planned")]
    PlanFrame(#[source] FramePlanError<Infallible>),
    #[error("a frame of the simulated surface could not be drawn")]
    DrawFrame(#[source] DrawError),
    #[error("no more surface ids could be issued")]
    SurfaceIds(#[from] IdsExhausted),
    #[error("a frame to read a report of the host failed")]
    ReadReport(#[from] FrameFailure),
    #[error("a pixel of the simulated surface could not be read")]
    ReadPixel(#[source] PixelBufferError),
    #[error("the painter of a test failed")]
    Painter(#[from] lavashell_renderer::Error),
    #[error("the platform of the AOSP host failed")]
    Aosp(#[from] AospError),
    #[error("the AOSP host failed")]
    Host(#[from] AospHostError),
    #[error("the native window of a test reports no size")]
    WindowSize(#[from] WindowSizeStatus),
    #[error("the mailbox of the reports closed")]
    Closed(#[from] Closed),
    #[error("cannot build the scene of a test")]
    Scene(#[from] ApplyError),
    #[error("the commands of a test do not make a packet")]
    Packet(#[from] UnbalancedRestore),
    #[error("a number used by a test is not a valid value")]
    Number(#[from] NumberError),
    #[error("the scroll physics of a test are not valid")]
    ScrollPhysics(#[from] ScrollPhysicsError),
    #[error("a test set a frame timing with a zero interval")]
    DueTimes(#[from] FrameIntervalIsZero),
    #[error("cannot install the logger that records the warnings of a test")]
    InstallLogger(#[source] &'static SetLoggerError),
    #[error("the latch found no new frame, but {0:?}")]
    NoNewFrame(Latch),
    #[error("a length of a test is negative")]
    NegativeLength(#[from] TryFromIntError),
    #[error("the sizes of a test are not valid buffer sizes")]
    BufferSizes(#[from] BufferSizesError),
    #[error("the screen reported no pointer entering its surface")]
    NoPointerEntered,
    #[error("the native window belongs to a display or to a deleted reader")]
    NotAReaderWindow,
    #[error("the producer is not writing the buffer {0}")]
    NotBeingWritten(u64),
    #[error("cannot signal the fence of a buffer being written")]
    SignalFence(#[source] std::io::Error),
    #[error("cannot read which file a fence refers to")]
    FenceInode(#[source] std::io::Error),
    #[error("cannot create the pipe whose end a test watches")]
    CreatePipe(#[source] rustix::io::Errno),
    #[error("cannot write into the pipe whose end a test watches")]
    WritePipe(#[source] rustix::io::Errno),
    #[error("cannot create the event that wakes the reader of display frame requests")]
    CreateRequestEvent(#[source] rustix::io::Errno),
    #[error("cannot read the event that wakes the reader of display frame requests")]
    ReadRequestEvent(#[source] rustix::io::Errno),
    #[error("cannot poll the event that wakes the reader of display frame requests")]
    PollRequestEvent(#[source] rustix::io::Errno),
    #[error("cannot open a pipe for a pipe transfer of a test")]
    OpenPipe(#[source] rustix::io::Errno),
    #[error("cannot read the capacity of a pipe of a test")]
    PipeCapacity(#[source] rustix::io::Errno),
    #[error("cannot move the bytes of a pipe of a test")]
    MovePipeBytes(#[source] std::io::Error),
    #[error("the pipe transfers of a test failed")]
    PipeTransfers(#[from] PipeError),
    #[error("a drained pipe of a test reported a failure")]
    Drain(#[from] DrainError),
    #[error("the pipe transfers of a test ended without reporting a drained pipe")]
    NoDrainedPipe(#[from] RecvError),
    #[error("cannot read the flags of a pipe of a test")]
    ReadPipeFlags(#[source] rustix::io::Errno),
    #[error("cannot make a pipe of a test blocking")]
    SetPipeBlocking(#[source] rustix::io::Errno),
    #[error("the host reported unexpected clipboard events: {0:?}")]
    Unexpected(Vec<ClipboardEvent>),
    #[error("the field of a test has no text session with surrounding text")]
    NoSurroundingText,
    #[error("the edited text in the test does not have offsets in code units")]
    NoEditedText,
    #[error("the host does not describe an editor for the input method in the test")]
    NoEditorSettings,
    #[error("a preedit of a test is not valid")]
    Preedit(#[from] PreeditError),
    #[error("the surrounding text in the test has a cursor inside a character")]
    OffBoundary(#[from] OffBoundary),
    #[error("the test run ended before the host sent an answer")]
    RunEnded(#[from] RunEnded),
    #[error("the host did not send an answer to a question about the edited field")]
    Unanswered(#[source] RecvError),
    #[error("the host reported unexpected drag events: {0:?}")]
    UnexpectedDrags(Vec<DragReport>),
    #[error("the host refused to receive a drop that the test expected to receive")]
    RefusedDrop(#[source] DragReceiveRefusal),
    #[error("the host ended before it called the drag control of the test")]
    NoDragControlCall(#[source] RecvError),
    #[error("the test that runs in a process of its own failed")]
    ChildTest(#[from] ChildTestError),
    #[error("cannot open the null device to find the lowest free file descriptor")]
    OpenNullDevice(#[source] std::io::Error),
    #[error("the lowest free file descriptor of a test is not a valid resource limit")]
    DescriptorNumber(#[source] TryFromIntError),
    #[error("cannot change the limit of open file descriptors of a test")]
    LimitDescriptors(#[source] rustix::io::Errno),
    #[error("the host does not describe the accessible view {0:?} of a test")]
    NoAccessibleNode(AccessibleView),
    #[error("the host view of a test lists the accessible children {0:?}")]
    AccessibleChildren(Vec<AccessibleView>),
    #[error("the host reported the unexpected accessibility event {0:?}")]
    UnexpectedAccessibilityEvent(AccessibilityEvent),
}
