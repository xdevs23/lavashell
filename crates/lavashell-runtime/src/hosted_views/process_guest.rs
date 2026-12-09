// SPDX-License-Identifier: GPL-3.0-only
use lavashell_actor::{Closed, Outlet};
use lavashell_core::accessibility::{AccessibilityTree, ActionOutcome, ActionRequest};
use lavashell_core::frame::FrameTime;
use lavashell_core::geometry::Viewport;
use lavashell_core::input_method::{TextCommand, TextSession};
use lavashell_core::scene::ChangeSink;
use lavashell_core::view::{BubbleTicket, Cursor, GraftDelivery};
use std::time::Duration;

pub trait ProcessGuest {
    fn wake_on_arrival(&self, wake: Outlet<()>);

    fn deliver(&self, delivery: GraftDelivery);

    fn receive(&self) -> Vec<BubbleTicket>;

    fn needs_frame(&self, now: Duration) -> bool;

    fn next_deadline(&self) -> Option<Duration>;

    fn frame_into(
        &self,
        viewport: Viewport,
        timing: FrameTime,
        sink: &mut dyn ChangeSink<Error = Closed>,
    ) -> Result<(), Closed>;

    fn presented(&self, at: Duration, refresh: Option<Duration>);

    fn cursor(&self) -> Cursor;

    fn text_session(&self) -> Option<TextSession>;

    fn apply_text(&self, command: TextCommand);

    fn set_accessibility_active(&self, active: bool);

    fn accessibility_revision(&self) -> Option<u64>;

    fn accessibility_tree(&self) -> Option<AccessibilityTree>;

    fn accessibility_action(&self, request: ActionRequest) -> ActionOutcome;
}
