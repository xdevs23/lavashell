// SPDX-License-Identifier: GPL-3.0-only
use lavashell_actor::{Closed, Outlet};
use lavashell_core::geometry::Viewport;
use lavashell_core::input_method::{TextCommand, TextSession};
use lavashell_core::scene::ChangeSink;
use lavashell_core::view::{BubbleTicket, Cursor, GraftDelivery};

pub trait ProcessGuest {
    fn wake_on_arrival(&self, wake: Outlet<()>);

    fn deliver(&self, delivery: GraftDelivery);

    fn receive(&self) -> Vec<BubbleTicket>;

    fn needs_frame(&self) -> bool;

    fn frame_into(
        &self,
        viewport: Viewport,
        sink: &mut dyn ChangeSink<Error = Closed>,
    ) -> Result<(), Closed>;

    fn cursor(&self) -> Cursor;

    fn text_session(&self) -> Option<TextSession>;

    fn apply_text(&self, command: TextCommand);
}
