// SPDX-License-Identifier: GPL-3.0-only

#![cfg(any(target_os = "android", test))]

mod animator_scale;
#[cfg(target_os = "android")]
mod aosp;
mod buffer_importer;
mod buffer_sampling;
mod buffer_sizes;
mod display_frame_requests;
#[cfg(target_os = "android")]
mod display_frames;
mod drawn_families;
mod error;
mod fenced_image;
mod gestures;
#[cfg(target_os = "android")]
mod hardware_buffer;
mod host;
#[cfg(target_os = "android")]
mod host_jni;
mod input;
mod java_object_error;
mod layout_direction;
mod layout_size;
#[cfg(target_os = "android")]
mod motion_jni;
mod native_window;
mod output;
#[cfg_attr(not(target_os = "android"), path = "platform/simulated.rs")]
mod platform;
#[cfg(target_os = "android")]
mod presentation;
mod presentation_timing;
mod settings;
mod streams;
#[cfg(target_os = "android")]
mod surface_jni;
mod surface_stream;
mod system_colors;
mod theme_fonts;
#[cfg(target_os = "android")]
mod theme_fonts_jni;

pub use animator_scale::UnusableDurationScale;
#[cfg(target_os = "android")]
pub use aosp::{Aosp, AospSetup, register_drawn_fonts};
pub use buffer_sizes::{BufferSizes, BufferSizesError};
#[cfg(target_os = "android")]
pub use display_frames::DisplayFramesError;
pub use error::Error;
#[cfg(target_os = "android")]
pub use hardware_buffer::{HardwareBufferMemory, PropertiesError};
pub use host::{
    AospError, AospHost, AospHostError, FrameTimeline, HostLink, HostScreen, RunEnded, WatchError,
    run_on_streams,
};
#[cfg(target_os = "android")]
pub use host_jni::{animation_speed_of, cache_directory_of, configuration_of, display_of};
pub use input::{
    HistoricalPositions, MotionEvent, PixelPosition, TouchAction, TouchPointer, TouchPositions,
};
pub use java_object_error::JavaObjectError;
pub use layout_size::LayoutSize;
#[cfg(target_os = "android")]
pub use motion_jni::{MalformedMotion, motion_event_of};
pub use native_window::NativeWindow;
pub use output::HostDisplay;
#[cfg(target_os = "android")]
pub use presentation::AospPresentation;
pub use presentation_timing::PresentationTiming;
pub use settings::HostConfiguration;
pub use streams::AospStreams;
#[cfg(target_os = "android")]
pub use surface_jni::{surface_of_window, window_of_surface};
pub use surface_stream::{StreamFormat, SurfaceStream};
pub use theme_fonts::{DrawnFamily, ThemedFamilies, ThemedFamily, ThemedFont};

#[cfg(all(test, not(target_os = "android")))]
mod tests;
