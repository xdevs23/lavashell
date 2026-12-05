// SPDX-License-Identifier: GPL-3.0-only
use super::*;
use crate::native::wire_messages::test_error::WireTestError;
use crate::native::wire_messages::{FakeCompositor, WireMessage, advertised, string_argument};
use crate::test_error::TestError;
use lavashell_core::geometry::Rect;
use lavashell_core::input_method::{
    Capitalization, FieldPresses, FieldText, Preedit, SessionId, SurroundingText, TextHints,
    TextPurpose,
};
use lavashell_core::units::Dp;
use lavashell_test_fixtures::issued_surface_id;
use sctk::reexports::client::protocol::wl_compositor::WlCompositor;
use sctk::reexports::client::{EventQueue, delegate_noop};
use sctk::reexports::protocols::wp::text_input::zv3::client::zwp_text_input_manager_v3;
use zwp_text_input_v3::{ChangeCause, ContentHint, ContentPurpose};

struct TextInputClient {
    text_inputs: TextInputs,
    surface: WlSurface,
    window: SurfaceId,
    reported: Vec<(SurfaceId, TextCommand)>,
}

impl TextInputHandler for TextInputClient {
    fn text_inputs(&mut self) -> &mut TextInputs {
        &mut self.text_inputs
    }

    fn surface_of(&self, wl: &WlSurface) -> Option<SurfaceId> {
        (wl == &self.surface).then_some(self.window)
    }

    fn report_text(&mut self, surface: SurfaceId, command: TextCommand) {
        self.reported.push((surface, command));
    }
}

sctk::delegate_dispatch2!(TextInputClient);

delegate_noop!(TextInputClient: ignore ZwpTextInputManagerV3);

delegate_noop!(TextInputClient: ignore WlSeat);

delegate_noop!(TextInputClient: ignore WlCompositor);

delegate_noop!(TextInputClient: ignore WlSurface);

fn object(proxy: &impl Proxy) -> u32 {
    proxy.id().protocol_id()
}

fn word(value: i32) -> u32 {
    value.cast_unsigned()
}

fn caret_at(x: f64) -> Rect {
    Rect::new(Dp::new(x), Dp::new(20.0), Dp::new(1.0), Dp::new(18.0))
}

fn session(text: FieldText, caret: Rect) -> TextSession {
    TextSession {
        id: SessionId(1),
        presses: FieldPresses(0),
        hints: TextHints {
            action: None,
            purpose: TextPurpose::Email,
            capitalization: Capitalization::Words,
        },
        multiline: false,
        text,
        caret_rect: Some(caret),
    }
}

fn surrounding(text: &str, cursor: usize, anchor: usize) -> Result<FieldText, TestError> {
    Ok(FieldText::Surrounding(SurroundingText::new(
        text.into(),
        cursor,
        anchor,
    )?))
}

struct TextInputWire {
    compositor: FakeCompositor,
    queue: EventQueue<TextInputClient>,
    client: TextInputClient,
    seat: WlSeat,
    created: Vec<WireMessage>,
}

impl TextInputWire {
    fn advertising(globals: &[(&str, u32)]) -> Result<Self, TestError> {
        let (mut compositor, globals, _queue_of_the_registry) =
            FakeCompositor::advertising(globals)?;
        let queue = compositor.connection.new_event_queue();
        let qh = queue.handle();
        let seat: WlSeat = (globals.bind(&qh, 1..=1, ())).map_err(WireTestError::from)?;
        let surfaces: WlCompositor = (globals.bind(&qh, 1..=1, ())).map_err(WireTestError::from)?;
        let surface = surfaces.create_surface(&qh, ());
        let mut text_inputs = TextInputs::bind(&globals, &qh);
        let _binds_and_surface_are_not_under_test = compositor.flush()?;
        text_inputs.add_seat(&seat, &qh);
        let created = compositor.flush()?;
        Ok(Self {
            compositor,
            queue,
            client: TextInputClient {
                text_inputs,
                surface,
                window: issued_surface_id(1)?,
                reported: Vec::new(),
            },
            seat,
            created,
        })
    }

    fn with_text_input() -> Result<Self, TestError> {
        Self::advertising(&[
            advertised::<WlCompositor>(),
            advertised::<WlSeat>(),
            advertised::<ZwpTextInputManagerV3>(),
        ])
    }

    fn entered(session: Option<TextSession>) -> Result<Self, TestError> {
        let mut wire = Self::with_text_input()?;
        wire.set_session(session);
        assert_eq!(wire.enter()?, []);
        let _enabling_is_not_under_test = wire.requests()?;
        Ok(wire)
    }

    fn text_input(&self) -> Result<u32, TestError> {
        (self.client.text_inputs.seats.first())
            .map(|input| object(&input.object))
            .ok_or_else(|| WireTestError::Missing("text input of the seat").into())
    }

    fn manager(&self) -> Result<u32, TestError> {
        (self.client.text_inputs.manager.as_ref())
            .map(|TextInputManager(manager)| object(manager))
            .ok_or_else(|| WireTestError::Missing("text input manager").into())
    }

    fn set_session(&mut self, session: Option<TextSession>) {
        self.client
            .text_inputs
            .set_session(self.client.window, session);
    }

    fn send(&mut self, opcode: u16, arguments: &[u32]) -> Result<(), TestError> {
        let text_input = self.text_input()?;
        self.compositor.send_event(text_input, opcode, arguments)
    }

    fn send_text(&mut self, opcode: u16, text: &str, rest: &[u32]) -> Result<(), TestError> {
        self.send(opcode, &[string_argument(text)?.as_slice(), rest].concat())
    }

    fn enter(&mut self) -> Result<Vec<(SurfaceId, TextCommand)>, TestError> {
        let surface = object(&self.client.surface);
        self.send(zwp_text_input_v3::EVT_ENTER_OPCODE, &[surface])?;
        self.dispatch()
    }

    fn leave(&mut self) -> Result<Vec<(SurfaceId, TextCommand)>, TestError> {
        let surface = object(&self.client.surface);
        self.send(zwp_text_input_v3::EVT_LEAVE_OPCODE, &[surface])?;
        self.dispatch()
    }

    fn done(&mut self, serial: u32) -> Result<Vec<(SurfaceId, TextCommand)>, TestError> {
        self.send(zwp_text_input_v3::EVT_DONE_OPCODE, &[serial])?;
        self.dispatch()
    }

    fn dispatch(&mut self) -> Result<Vec<(SurfaceId, TextCommand)>, TestError> {
        let _dispatched = (self.queue)
            .blocking_dispatch(&mut self.client)
            .map_err(WireTestError::from)?;
        Ok(std::mem::take(&mut self.client.reported))
    }

    fn requests(&mut self) -> Result<Vec<WireMessage>, TestError> {
        let text_input = self.text_input()?;
        self.compositor.flush_object(text_input)
    }

    fn request(&self, opcode: u16, arguments: &[u32]) -> Result<WireMessage, TestError> {
        Ok(WireMessage::new(self.text_input()?, opcode, arguments))
    }

    fn content_type(
        &self,
        hint: ContentHint,
        purpose: ContentPurpose,
    ) -> Result<WireMessage, TestError> {
        let arguments = [hint.bits(), u32::from(purpose)];
        self.request(zwp_text_input_v3::REQ_SET_CONTENT_TYPE_OPCODE, &arguments)
    }

    fn cursor_rectangle(&self, x: i32) -> Result<WireMessage, TestError> {
        let arguments = [word(x), word(20), word(1), word(18)];
        self.request(
            zwp_text_input_v3::REQ_SET_CURSOR_RECTANGLE_OPCODE,
            &arguments,
        )
    }

    fn surrounding_text(
        &self,
        text: &str,
        cursor: i32,
        anchor: i32,
    ) -> Result<WireMessage, TestError> {
        let arguments = [string_argument(text)?, vec![word(cursor), word(anchor)]].concat();
        self.request(
            zwp_text_input_v3::REQ_SET_SURROUNDING_TEXT_OPCODE,
            &arguments,
        )
    }

    fn enable(&self) -> Result<WireMessage, TestError> {
        self.request(zwp_text_input_v3::REQ_ENABLE_OPCODE, &[])
    }

    fn disable(&self) -> Result<WireMessage, TestError> {
        self.request(zwp_text_input_v3::REQ_DISABLE_OPCODE, &[])
    }

    fn commit(&self) -> Result<WireMessage, TestError> {
        self.request(zwp_text_input_v3::REQ_COMMIT_OPCODE, &[])
    }
}

#[test]
fn a_compositor_without_text_input_offers_no_input_methods_and_sends_nothing()
-> Result<(), TestError> {
    let mut wire =
        TextInputWire::advertising(&[advertised::<WlCompositor>(), advertised::<WlSeat>()])?;
    assert_eq!(wire.client.text_inputs.capability(), None);
    assert!(wire.client.text_inputs.seats.is_empty());
    assert_eq!(wire.created, []);
    wire.set_session(Some(session(FieldText::Unknown, caret_at(10.0))));
    assert_eq!(wire.compositor.flush()?, []);
    Ok(())
}

#[test]
fn each_seat_gets_one_text_input_from_the_manager() -> Result<(), TestError> {
    let mut wire = TextInputWire::with_text_input()?;
    assert_eq!(
        wire.client.text_inputs.capability(),
        Some(Capability::InputMethods)
    );
    let created = WireMessage::new(
        wire.manager()?,
        zwp_text_input_manager_v3::REQ_GET_TEXT_INPUT_OPCODE,
        &[wire.text_input()?, object(&wire.seat)],
    );
    assert_eq!(wire.created, [created]);
    let qh = wire.queue.handle();
    wire.client.text_inputs.add_seat(&wire.seat, &qh);
    assert_eq!(wire.compositor.flush()?, []);
    Ok(())
}

#[test]
fn entering_the_surface_of_a_session_enables_the_text_input_with_the_state_of_the_field()
-> Result<(), TestError> {
    let mut wire = TextInputWire::with_text_input()?;
    let text = surrounding("hello", 5, 2)?;
    wire.set_session(Some(session(text, caret_at(10.4))));
    assert_eq!(wire.requests()?, []);
    assert_eq!(wire.enter()?, []);
    let enabled = [
        wire.enable()?,
        wire.content_type(ContentHint::Titlecase, ContentPurpose::Email)?,
        wire.cursor_rectangle(10)?,
        wire.surrounding_text("hello", 5, 2)?,
        wire.commit()?,
    ];
    assert_eq!(wire.requests()?, enabled);
    Ok(())
}

#[test]
fn a_change_of_the_session_sends_only_what_changed_and_a_cleared_session_disables()
-> Result<(), TestError> {
    let text = surrounding("hello", 5, 5)?;
    let mut wire = TextInputWire::entered(Some(session(text.clone(), caret_at(10.0))))?;
    wire.set_session(Some(session(text.clone(), caret_at(30.0))));
    assert_eq!(
        wire.requests()?,
        [wire.cursor_rectangle(30)?, wire.commit()?]
    );
    wire.set_session(Some(session(text, caret_at(30.0))));
    assert_eq!(wire.requests()?, []);
    let typed = surrounding("hello!", 6, 6)?;
    wire.set_session(Some(session(typed, caret_at(30.0))));
    let cause = wire.request(
        zwp_text_input_v3::REQ_SET_TEXT_CHANGE_CAUSE_OPCODE,
        &[u32::from(ChangeCause::Other)],
    )?;
    let changed = [
        wire.surrounding_text("hello!", 6, 6)?,
        cause,
        wire.commit()?,
    ];
    assert_eq!(wire.requests()?, changed);
    wire.set_session(None);
    assert_eq!(wire.requests()?, [wire.disable()?, wire.commit()?]);
    Ok(())
}

#[test]
fn a_protected_field_is_sent_as_hidden_sensitive_password_without_its_text() -> Result<(), TestError>
{
    let mut wire = TextInputWire::with_text_input()?;
    let mut protected = session(FieldText::Protected, caret_at(10.0));
    protected.hints = TextHints::default();
    wire.set_session(Some(protected));
    let _no_command_on_enter = wire.enter()?;
    let hidden = ContentHint::HiddenText | ContentHint::SensitiveData;
    let enabled = [
        wire.enable()?,
        wire.content_type(hidden, ContentPurpose::Password)?,
        wire.cursor_rectangle(10)?,
        wire.commit()?,
    ];
    assert_eq!(wire.requests()?, enabled);
    Ok(())
}

#[test]
fn buffered_changes_reach_the_surface_on_done_in_the_order_of_the_protocol() -> Result<(), TestError>
{
    let text = surrounding("ab", 2, 2)?;
    let mut wire = TextInputWire::entered(Some(session(text, caret_at(10.0))))?;
    let window = wire.client.window;
    wire.send_text(
        zwp_text_input_v3::EVT_PREEDIT_STRING_OPCODE,
        "ka",
        &[word(0), word(2)],
    )?;
    wire.send_text(zwp_text_input_v3::EVT_COMMIT_STRING_OPCODE, "日", &[])?;
    wire.send(
        zwp_text_input_v3::EVT_DELETE_SURROUNDING_TEXT_OPCODE,
        &[1, 0],
    )?;
    assert_eq!(wire.dispatch()?, []);
    let preedit = Preedit::new("ka".to_owned(), Some(0..2))?;
    let applied = [
        (
            window,
            TextCommand::DeleteSurrounding {
                before: 1,
                after: 0,
            },
        ),
        (window, TextCommand::Commit("日".to_owned())),
        (window, TextCommand::SetPreedit(Some(preedit))),
    ];
    assert_eq!(wire.done(1)?, applied);
    wire.set_session(Some(session(surrounding("a日", 4, 4)?, caret_at(20.0))));
    let changed = [
        wire.cursor_rectangle(20)?,
        wire.surrounding_text("a日", 4, 4)?,
        wire.commit()?,
    ];
    assert_eq!(wire.requests()?, changed);
    assert_eq!(wire.done(2)?, [(window, TextCommand::SetPreedit(None))]);
    Ok(())
}

#[test]
fn a_preedit_without_text_or_with_a_hidden_or_misplaced_cursor_is_forwarded_as_the_protocol_allows()
-> Result<(), TestError> {
    let mut wire = TextInputWire::entered(Some(session(FieldText::Unknown, caret_at(10.0))))?;
    let window = wire.client.window;
    let preedit_string = zwp_text_input_v3::EVT_PREEDIT_STRING_OPCODE;
    let hidden = Preedit::new("ka".to_owned(), None)?;
    let cases = [
        ("", [word(0), word(0)], None),
        ("ka", [word(-1), word(-1)], Some(hidden.clone())),
        ("ka", [word(-2), word(1)], Some(hidden.clone())),
        ("ka", [word(2), word(1)], Some(hidden)),
    ];
    for (text, cursor, expected) in cases {
        wire.send_text(preedit_string, text, &cursor)?;
        let reported = wire.done(1)?;
        assert_eq!(reported, [(window, TextCommand::SetPreedit(expected))]);
    }
    Ok(())
}

#[test]
fn a_done_behind_the_commits_applies_its_changes_and_later_session_changes_are_still_sent()
-> Result<(), TestError> {
    let mut wire = TextInputWire::entered(Some(session(surrounding("", 0, 0)?, caret_at(10.0))))?;
    let window = wire.client.window;
    wire.set_session(Some(session(surrounding("", 0, 0)?, caret_at(20.0))));
    assert_eq!(
        wire.requests()?,
        [wire.cursor_rectangle(20)?, wire.commit()?]
    );
    wire.send_text(zwp_text_input_v3::EVT_COMMIT_STRING_OPCODE, "a", &[])?;
    let applied = [
        (window, TextCommand::Commit("a".to_owned())),
        (window, TextCommand::SetPreedit(None)),
    ];
    assert_eq!(wire.done(1)?, applied);
    assert_eq!(wire.requests()?, []);
    wire.set_session(Some(session(surrounding("a", 1, 1)?, caret_at(30.0))));
    let committed_by_the_input_method = [
        wire.cursor_rectangle(30)?,
        wire.surrounding_text("a", 1, 1)?,
        wire.commit()?,
    ];
    assert_eq!(wire.requests()?, committed_by_the_input_method);
    wire.set_session(Some(session(surrounding("ab", 2, 2)?, caret_at(40.0))));
    let cause = wire.request(
        zwp_text_input_v3::REQ_SET_TEXT_CHANGE_CAUSE_OPCODE,
        &[u32::from(ChangeCause::Other)],
    )?;
    let typed = [
        wire.cursor_rectangle(40)?,
        wire.surrounding_text("ab", 2, 2)?,
        cause,
        wire.commit()?,
    ];
    assert_eq!(wire.requests()?, typed);
    Ok(())
}

#[test]
fn leaving_the_surface_clears_its_preedit_and_buffered_changes_without_further_requests()
-> Result<(), TestError> {
    let text = FieldText::Unknown;
    let mut wire = TextInputWire::entered(Some(session(text.clone(), caret_at(10.0))))?;
    let window = wire.client.window;
    wire.send_text(zwp_text_input_v3::EVT_COMMIT_STRING_OPCODE, "a", &[])?;
    assert_eq!(wire.leave()?, [(window, TextCommand::SetPreedit(None))]);
    assert_eq!(wire.requests()?, []);
    wire.set_session(Some(session(text.clone(), caret_at(20.0))));
    assert_eq!(wire.requests()?, []);
    assert_eq!(wire.done(2)?, []);
    assert_eq!(wire.enter()?, []);
    let enabled = [
        wire.enable()?,
        wire.content_type(ContentHint::Titlecase, ContentPurpose::Email)?,
        wire.cursor_rectangle(20)?,
        wire.commit()?,
    ];
    assert_eq!(wire.requests()?, enabled);
    assert_eq!(wire.done(2)?, [(window, TextCommand::SetPreedit(None))]);
    Ok(())
}

#[test]
fn a_destroyed_surface_stops_the_text_input_that_was_on_it_without_further_requests()
-> Result<(), TestError> {
    let mut wire = TextInputWire::entered(Some(session(FieldText::Unknown, caret_at(10.0))))?;
    let window = wire.client.window;
    wire.client.text_inputs.forget_surface(window);
    assert_eq!(wire.requests()?, []);
    wire.set_session(Some(session(FieldText::Unknown, caret_at(20.0))));
    assert_eq!(wire.requests()?, []);
    Ok(())
}

#[test]
fn a_removed_seat_destroys_its_text_input_and_clears_the_preedit_of_its_surface()
-> Result<(), TestError> {
    let mut wire = TextInputWire::entered(Some(session(FieldText::Unknown, caret_at(10.0))))?;
    let window = wire.client.window;
    let destroyed = wire.request(zwp_text_input_v3::REQ_DESTROY_OPCODE, &[])?;
    let removed = wire.client.text_inputs.remove_seat(&wire.seat);
    assert_eq!(removed, Some((window, TextCommand::SetPreedit(None))));
    assert_eq!(wire.compositor.flush()?, [destroyed]);
    assert_eq!(wire.client.text_inputs.remove_seat(&wire.seat), None);
    Ok(())
}

#[test]
fn dropped_text_inputs_destroy_each_text_input_before_the_manager() -> Result<(), TestError> {
    let mut wire = TextInputWire::with_text_input()?;
    let destroyed = [
        wire.request(zwp_text_input_v3::REQ_DESTROY_OPCODE, &[])?,
        WireMessage::new(
            wire.manager()?,
            zwp_text_input_manager_v3::REQ_DESTROY_OPCODE,
            &[],
        ),
    ];
    let TextInputClient { text_inputs, .. } = wire.client;
    drop(text_inputs);
    assert_eq!(wire.compositor.flush()?, destroyed);
    Ok(())
}
