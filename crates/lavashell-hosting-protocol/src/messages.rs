// SPDX-License-Identifier: GPL-3.0-only

mod accessibility;
mod guest;
mod host;
mod input;
pub(crate) mod list;
mod refresh;
mod scene;
mod surface;

pub use accessibility::{
    AccessibilityChange, AccessibilityControl, AccessibilityHead, AccessibilityRevision,
};
pub(crate) use guest::GuestHead;
pub use guest::{FocusRequest, GuestMessage, GuestRead};
pub use host::{GuestList, GuestViewport, HostFacts, HostMessage, ListPull, TextInput};
pub use input::{ForwardedInput, InputSequence, InputVerdict};
pub use list::{ListRead, ListRevision, StreamedList, UpdateBase};
pub use refresh::{
    FixedRate, FrameDue, FrameSequence, MonotonicInstant, NonZeroDuration, Presented,
    RefreshConfig, RefreshSetting, RefreshTarget,
};
pub use scene::{SceneElement, SceneHead, SceneRevision, SurfacePlacement};
pub use surface::{
    AttachmentIndex, ColorEncoding, FormatListedTwice, FormatModifier, GuestDevice, HandedBuffer,
    HandedSurface, MOST_BUFFER_PLANES, MOST_HANDED_BUFFERS, PlaneLayout, Present, PresentTiming,
    Primaries, RecolorSurface, Released, RgbFormat, SupportedFormat, SupportedFormats,
    SurfaceAccess, SurfaceAlpha, SurfaceAnswer, SurfaceColor, SurfaceFormat, SurfaceId,
    SurfaceOutcome, SurfacePixels, SurfaceRefusal, SurfaceRequest, SurfaceSize, Transfer,
    YcbcrEncoding, YcbcrFormat, YcbcrModel, YcbcrRange,
};
