// SPDX-License-Identifier: GPL-3.0-only
use super::accessible_tree::AccessibilityMessage;
use super::edited_field::FieldMessage;
use super::host_window::HostWindow;
use super::shown_pointer_icon::PointerIconListener;
use super::{AospHost, HostMessage};
use crate::input::MotionEvent;
use crate::key_input::KeyInput;
use crate::layout_size::LayoutSize;
use crate::native_api::NativeApi;
use crate::native_window::NativeWindow;
use crate::output::HostDisplay;
use crate::pointer_icon::SystemPointerIcon;
use lavashell_core::frame::{FrameDemand, FrameDueTimes};
use lavashell_platform::OutputId;
use std::sync::mpsc;

pub(crate) enum ScreenMessage<P: NativeApi> {
    SurfaceCreated(HostWindow<P>),
    SurfaceChanged,
    SurfaceDestroyed(mpsc::SyncSender<()>),
    DisplayReady,
    DisplayChanged(HostDisplay),
    LayoutSize(Option<LayoutSize>),
    PointerIconListener(PointerIconListener),
    InputFocus(bool),
    Field(FieldMessage),
    Accessibility(AccessibilityMessage),
}

pub struct HostScreen<P: NativeApi> {
    output: OutputId,
    host: AospHost<P>,
}

impl<P: NativeApi> Drop for HostScreen<P> {
    fn drop(&mut self) {
        self.host.send(HostMessage::ScreenRemoved(self.output));
    }
}

impl<P: NativeApi> HostScreen<P> {
    pub(super) fn new(output: OutputId, host: AospHost<P>) -> Self {
        Self { output, host }
    }

    #[must_use]
    pub fn output(&self) -> OutputId {
        self.output
    }

    pub fn surface_created(&self, window: NativeWindow<P>) {
        let window = HostWindow::display_timed(window);
        self.send(ScreenMessage::SurfaceCreated(window));
    }

    pub fn app_timed_surface_created(
        &self,
        window: NativeWindow<P>,
        due_times: FrameDueTimes,
        on_frame_demand: impl Fn(FrameDemand) + Send + 'static,
    ) {
        let window = HostWindow::app_timed(window, due_times, on_frame_demand);
        self.send(ScreenMessage::SurfaceCreated(window));
    }

    pub fn surface_changed(&self) {
        self.send(ScreenMessage::SurfaceChanged);
    }

    pub fn surface_destroyed(&self) {
        let (retired, waiter) = mpsc::sync_channel(1);
        self.send(ScreenMessage::SurfaceDestroyed(retired));
        let _retired_or_ended = waiter.recv();
    }

    pub fn display_ready(&self) {
        self.send(ScreenMessage::DisplayReady);
    }

    pub fn display_changed(&self, display: HostDisplay) {
        self.send(ScreenMessage::DisplayChanged(display));
    }

    pub fn set_layout_size(&self, size: Option<LayoutSize>) {
        self.send(ScreenMessage::LayoutSize(size));
    }

    pub fn listen_to_pointer_icon(
        &self,
        on_pointer_icon: impl Fn(SystemPointerIcon) + Send + 'static,
    ) {
        let listener = Box::new(on_pointer_icon);
        self.send(ScreenMessage::PointerIconListener(listener));
    }

    pub fn motion(&self, event: MotionEvent) {
        self.host.send(HostMessage::Motion(self.output, event));
    }

    pub fn key(&self, input: KeyInput) {
        self.host.send(HostMessage::Key(self.output, input));
    }

    pub fn input_focus_changed(&self, focused: bool) {
        self.send(ScreenMessage::InputFocus(focused));
    }

    pub(super) fn post(&self, message: HostMessage<P>) {
        self.host.send(message);
    }

    pub(super) fn send(&self, message: ScreenMessage<P>) {
        self.host.send(HostMessage::Screen(self.output, message));
    }
}
