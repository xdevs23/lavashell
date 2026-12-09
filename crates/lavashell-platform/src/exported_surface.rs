// SPDX-License-Identifier: GPL-3.0-only
use lavashell_actor::Outlet;
use lavashell_core::image::StreamId;
use lavashell_draw::ExternalColor;
use std::mem;
use std::num::{NonZeroU8, NonZeroU32};
#[cfg(unix)]
use std::os::fd::OwnedFd;
use std::sync::{Arc, Mutex, PoisonError};

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct FormatModifier(pub u64);

impl FormatModifier {
    // https://github.com/torvalds/linux/blob/v7.2/include/uapi/drm/drm_fourcc.h
    pub const LINEAR: Self = Self(0);
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct RenderNodeId(pub u64);

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct SurfaceGeneration(pub u64);

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct BufferIndex(pub u8);

impl BufferIndex {
    #[must_use]
    pub fn as_usize(self) -> usize {
        usize::from(self.0)
    }
}

#[cfg(unix)]
pub type ExportedFence = OwnedFd;

#[cfg(not(unix))]
#[derive(Debug)]
pub enum ExportedFence {}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum ExportedFormat {
    Rgba8,
    Rgb10A2,
    RgbaF16,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ExportedAccess {
    Cpu,
    Gpu,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ExportedSurfaceSpec {
    pub width: NonZeroU32,
    pub height: NonZeroU32,
    pub format: ExportedFormat,
    pub access: ExportedAccess,
    pub buffers: NonZeroU8,
    pub allowed_modifiers: Option<Vec<FormatModifier>>,
    pub guest_render_node: Option<RenderNodeId>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ExportedPlane {
    pub offset: u64,
    pub row_stride: NonZeroU32,
}

#[cfg(unix)]
#[derive(Debug)]
pub struct ExportedDmaBuf {
    pub fd: OwnedFd,
    pub planes: Vec<ExportedPlane>,
}

#[derive(Debug)]
pub enum ExportedBacking {
    #[cfg(unix)]
    DmaBuf {
        modifier: FormatModifier,
        buffers: Vec<ExportedDmaBuf>,
    },
}

#[derive(Debug)]
pub struct ExportedSurface {
    pub stream: StreamId,
    pub backing: ExportedBacking,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ExportedSurfaceRefusal {
    UnsupportedFormat,
    LargerThanDevice,
    OutOfDeviceMemory,
    Unavailable,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ExportedSurfaceService {
    Serviced,
    Unsupported,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, thiserror::Error)]
#[error("the exported surface queue is closed")]
pub struct ExportedSurfaceQueueClosed;

#[derive(Debug)]
pub enum ExportedSurfaceEvent {
    BufferReleased {
        stream: StreamId,
        buffer: BufferIndex,
        after: Option<ExportedFence>,
    },
    Lost {
        stream: StreamId,
    },
}

pub enum ExportedSurfaceCommand {
    Create {
        spec: ExportedSurfaceSpec,
        events: Outlet<ExportedSurfaceEvent>,
        reply: Outlet<Result<ExportedSurface, ExportedSurfaceRefusal>>,
    },
    Present {
        stream: StreamId,
        generation: SurfaceGeneration,
        buffer: BufferIndex,
        color: ExternalColor,
    },
    Recolor {
        stream: StreamId,
        generation: SurfaceGeneration,
        color: ExternalColor,
    },
    Destroy {
        stream: StreamId,
    },
}

enum QueueState {
    Open {
        commands: Vec<ExportedSurfaceCommand>,
        wake: Option<Outlet<()>>,
    },
    Closed,
}

#[derive(Clone)]
pub struct ExportedSurfaces {
    state: Arc<Mutex<QueueState>>,
}

#[derive(Clone)]
pub struct ExportedSurfaceQueue {
    state: Arc<Mutex<QueueState>>,
}

impl ExportedSurfaces {
    #[must_use]
    pub fn channel() -> (Self, ExportedSurfaceQueue) {
        let state = Arc::new(Mutex::new(QueueState::Open {
            commands: Vec::new(),
            wake: None,
        }));
        (
            Self {
                state: Arc::clone(&state),
            },
            ExportedSurfaceQueue { state },
        )
    }

    pub fn send(&self, command: ExportedSurfaceCommand) -> Result<(), ExportedSurfaceQueueClosed> {
        let wake = {
            let Ok(mut state) = self.state.lock() else {
                return Err(ExportedSurfaceQueueClosed);
            };
            match &mut *state {
                QueueState::Open { commands, wake } => {
                    commands.push(command);
                    wake.clone()
                }
                QueueState::Closed => return Err(ExportedSurfaceQueueClosed),
            }
        };
        if let Some(wake) = wake
            && wake.push(()).is_err()
        {
            log::debug!(
                "cannot wake the renderer for an exported surface command because the renderer ended"
            );
        }
        Ok(())
    }
}

impl ExportedSurfaceQueue {
    pub fn bind_wake(&self, wake: Outlet<()>) {
        let initial = {
            let Ok(mut state) = self.state.lock() else {
                return;
            };
            match &mut *state {
                QueueState::Open { wake: slot, .. } => {
                    let initial = wake.clone();
                    *slot = Some(wake);
                    Some(initial)
                }
                QueueState::Closed => None,
            }
        };
        if let Some(wake) = initial
            && wake.push(()).is_err()
        {
            log::debug!(
                "cannot wake the renderer for initial exported surface service because the renderer ended"
            );
        }
    }

    pub fn take_arrived(&self) -> Result<Vec<ExportedSurfaceCommand>, ExportedSurfaceQueueClosed> {
        let Ok(mut state) = self.state.lock() else {
            return Err(ExportedSurfaceQueueClosed);
        };
        match &mut *state {
            QueueState::Open { commands, .. } => Ok(mem::take(commands)),
            QueueState::Closed => Err(ExportedSurfaceQueueClosed),
        }
    }

    pub fn close(&self) {
        let pending = {
            let mut state = self.state.lock().unwrap_or_else(PoisonError::into_inner);
            match mem::replace(&mut *state, QueueState::Closed) {
                QueueState::Open { commands, .. } => commands,
                QueueState::Closed => Vec::new(),
            }
        };
        for command in pending {
            match command {
                ExportedSurfaceCommand::Create { reply, .. } => {
                    if reply
                        .push(Err(ExportedSurfaceRefusal::Unavailable))
                        .is_err()
                    {
                        log::debug!(
                            "the requester dropped before receiving the surface unavailability refusal"
                        );
                    }
                }
                ExportedSurfaceCommand::Present { stream, .. }
                | ExportedSurfaceCommand::Recolor { stream, .. }
                | ExportedSurfaceCommand::Destroy { stream } => {
                    log::debug!(
                        "dropped queued exported surface command for {stream:?} while closing the queue"
                    );
                }
            }
        }
    }
}
