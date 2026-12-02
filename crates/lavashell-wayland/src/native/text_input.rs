// SPDX-License-Identifier: GPL-3.0-only
use crate::bind::bind_optional;
use crate::sctk;
use lavashell_core::input_method::{TextCommand, TextSession};
use lavashell_core::surface::SurfaceId;
use lavashell_platform::Capability;
use sctk::dispatch2::Dispatch2;
use sctk::reexports::client::globals::GlobalList;
use sctk::reexports::client::protocol::wl_seat::WlSeat;
use sctk::reexports::client::protocol::wl_surface::WlSurface;
use sctk::reexports::client::{Connection, Dispatch, Proxy, QueueHandle};
use sctk::reexports::protocols::wp::text_input::zv3::client::{
    zwp_text_input_manager_v3::ZwpTextInputManagerV3,
    zwp_text_input_v3::{self, ZwpTextInputV3},
};
use std::collections::BTreeMap;

mod changes;
mod sent_state;

use changes::PendingChanges;
use sent_state::SentState;

pub(crate) trait TextInputHandler: Sized {
    fn text_inputs(&mut self) -> &mut TextInputs;

    fn surface_of(&self, wl: &WlSurface) -> Option<SurfaceId>;

    fn report_text(&mut self, surface: SurfaceId, command: TextCommand);
}

pub(crate) struct SeatTextInput;

pub(crate) struct TextInputs {
    seats: Vec<TextInput>,
    sessions: BTreeMap<SurfaceId, TextSession>,
    manager: Option<TextInputManager>,
}

impl TextInputs {
    pub(crate) fn bind<D>(globals: &GlobalList, qh: &QueueHandle<D>) -> Self
    where
        D: Dispatch<ZwpTextInputManagerV3, ()> + 'static,
    {
        let name = ZwpTextInputManagerV3::interface().name;
        Self {
            seats: Vec::new(),
            sessions: BTreeMap::new(),
            manager: bind_optional(name, globals.bind(qh, 1..=1, ())).map(TextInputManager),
        }
    }

    pub(crate) fn capability(&self) -> Option<Capability> {
        self.manager.as_ref().map(|_| Capability::InputMethods)
    }

    pub(crate) fn add_seat<D>(&mut self, seat: &WlSeat, qh: &QueueHandle<D>)
    where
        D: Dispatch<ZwpTextInputV3, SeatTextInput> + 'static,
    {
        let Some(TextInputManager(manager)) = &self.manager else {
            return;
        };
        if self.seats.iter().all(|input| &input.seat != seat) {
            let object = manager.get_text_input(seat, qh, SeatTextInput);
            self.seats.push(TextInput::new(seat.clone(), object));
        }
    }

    pub(crate) fn remove_seat(&mut self, seat: &WlSeat) -> Option<(SurfaceId, TextCommand)> {
        let index = self.seats.iter().position(|input| &input.seat == seat)?;
        let removed = self.seats.remove(index);
        removed
            .focus
            .map(|surface| (surface, TextCommand::SetPreedit(None)))
    }

    pub(crate) fn set_session(&mut self, surface: SurfaceId, session: Option<TextSession>) {
        let _replaced_session = match session {
            Some(session) => self.sessions.insert(surface, session),
            None => self.sessions.remove(&surface),
        };
        let session = self.sessions.get(&surface);
        for input in (self.seats.iter_mut()).filter(|input| input.focus == Some(surface)) {
            input.update(session);
        }
    }

    pub(crate) fn forget_surface(&mut self, surface: SurfaceId) {
        let _forgotten_session = self.sessions.remove(&surface);
        for input in (self.seats.iter_mut()).filter(|input| input.focus == Some(surface)) {
            let _surface_destroyed_with_its_preedit = input.leave();
        }
    }

    fn receive(
        &mut self,
        object: &ZwpTextInputV3,
        event: zwp_text_input_v3::Event,
        surface: Option<SurfaceId>,
    ) -> Vec<(SurfaceId, TextCommand)> {
        let Some(input) = self.seats.iter_mut().find(|input| &input.object == object) else {
            return Vec::new();
        };
        match event {
            zwp_text_input_v3::Event::Enter { .. } => {
                input.enter(surface, surface.and_then(|id| self.sessions.get(&id)));
                Vec::new()
            }
            zwp_text_input_v3::Event::Leave { .. } => (input.leave())
                .map(|left| (left, TextCommand::SetPreedit(None)))
                .into_iter()
                .collect(),
            zwp_text_input_v3::Event::Done { .. } => {
                let commands = input.done();
                input.focus.map_or_else(Vec::new, |surface| {
                    (commands.into_iter())
                        .map(|command| (surface, command))
                        .collect()
                })
            }
            changed => {
                input.pending.change(changed);
                Vec::new()
            }
        }
    }
}

struct TextInputManager(ZwpTextInputManagerV3);

impl Drop for TextInputManager {
    fn drop(&mut self) {
        self.0.destroy();
    }
}

struct TextInput {
    seat: WlSeat,
    object: ZwpTextInputV3,
    focus: Option<SurfaceId>,
    enabled: Option<SentState>,
    pending: PendingChanges,
    changed_by_input_method: bool,
}

impl TextInput {
    fn new(seat: WlSeat, object: ZwpTextInputV3) -> Self {
        Self {
            seat,
            object,
            focus: None,
            enabled: None,
            pending: PendingChanges::default(),
            changed_by_input_method: false,
        }
    }

    fn enter(&mut self, surface: Option<SurfaceId>, session: Option<&TextSession>) {
        self.focus = surface;
        self.enabled = None;
        self.pending = PendingChanges::default();
        self.update(session);
    }

    fn leave(&mut self) -> Option<SurfaceId> {
        self.enabled = None;
        self.pending = PendingChanges::default();
        self.focus.take()
    }

    fn done(&mut self) -> Vec<TextCommand> {
        let changes = std::mem::take(&mut self.pending);
        self.changed_by_input_method |= changes.edits_text();
        changes.commands()
    }

    fn update(&mut self, session: Option<&TextSession>) {
        if self.focus.is_none() {
            return;
        }
        let Some(session) = session else {
            if self.enabled.take().is_some() {
                self.object.disable();
                self.commit();
            }
            return;
        };
        let next = SentState::of(session);
        match &self.enabled {
            Some(sent) if sent.continues(&next) => {
                if *sent == next {
                    return;
                }
                let cause = (!self.changed_by_input_method)
                    .then_some(zwp_text_input_v3::ChangeCause::Other);
                next.send_changes(sent, cause, &self.object);
            }
            Some(_) | None => {
                self.object.enable();
                next.send_all(&self.object);
            }
        }
        self.commit();
        self.enabled = Some(next);
    }

    fn commit(&mut self) {
        self.object.commit();
        self.changed_by_input_method = false;
    }
}

impl Drop for TextInput {
    fn drop(&mut self) {
        self.object.destroy();
    }
}

impl<D: TextInputHandler> Dispatch2<ZwpTextInputV3, D> for SeatTextInput {
    fn event(
        &self,
        state: &mut D,
        object: &ZwpTextInputV3,
        event: zwp_text_input_v3::Event,
        _: &Connection,
        _: &QueueHandle<D>,
    ) {
        let surface = match &event {
            zwp_text_input_v3::Event::Enter { surface }
            | zwp_text_input_v3::Event::Leave { surface } => state.surface_of(surface),
            _ => None,
        };
        for (surface, command) in state.text_inputs().receive(object, event, surface) {
            state.report_text(surface, command);
        }
    }
}

#[cfg(test)]
mod wire_tests;
