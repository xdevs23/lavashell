// SPDX-License-Identifier: GPL-3.0-only
use crate::RunError;
use crate::registered::registered_store;
use lavashell_aosp::{AospSetup, register_drawn_fonts};
use lavashell_runtime::App;
use std::path::PathBuf;

pub use lavashell_aosp::{
    AospHost, AospHostError, DrawnFamily, FrameTimeline, HistoricalPositions, HostConfiguration,
    HostDisplay, HostLink, HostScreen, JavaObjectError, LayoutSize, MalformedMotion, MotionEvent,
    NativeWindow, PixelPosition, PresentationTiming, RunEnded, SystemPointerIcon, ThemedFamilies,
    ThemedFamily, ThemedFont, TouchAction, TouchPointer, TouchPositions, UnusableDurationScale,
    animation_speed_of, cache_directory_of, configuration_of, display_of, motion_event_of,
    pointer_icon_of, window_of_surface,
};
pub use lavashell_aosp::{
    ClipOffer, ClipReader, ClipSet, ClipText, ClipboardAccess, StreamCopy, SystemClipboard,
};
pub use lavashell_aosp::{KeyEventError, KeyInput, KeyPhase, key_input_of};
pub use lavashell_aosp::{UiThread, UiThreadError};
pub use lavashell_core::frame::{FrameDemand, FrameDueTimes, FrameIntervalIsZero};
pub use lavashell_core::platform::{AnimationSpeed, GestureThresholds};

pub type Platform = lavashell_aosp::Aosp;

pub fn run(app: App, link: HostLink, cache_directory: Option<PathBuf>) -> Result<(), RunError> {
    let mut store = registered_store();
    register_drawn_fonts(&mut store, &link);
    lavashell_runtime::run::<Platform>(app, store, |registered| {
        AospSetup::new(link, registered, cache_directory)
    })
    .map_err(RunError)
}
