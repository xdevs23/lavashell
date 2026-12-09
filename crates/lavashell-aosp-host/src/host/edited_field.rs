// SPDX-License-Identifier: GPL-3.0-only
#![forbid(unsafe_code)]
mod echoes;
mod held_commands;
mod mirror;

use super::screen::ScreenMessage;
use super::served_capabilities::ServedCapability;
use super::surface_followers::{ShownChange, SurfaceFollower};
use super::{AospReports, HostScreen, RunEnded};
use crate::input::ShownSurface;
use crate::native_api::NativeApi;
use crate::text_input::editor_settings::EditorKind;
use crate::text_input::utf16::Utf16Selection;
use crate::text_input::{
    CursorAnchor, CursorUpdates, EditedText, EditorSettings, ImeEdit, InputConnectionId,
    InputMethodControl,
};
use echoes::{Echoes, Recognized};
use held_commands::HeldCommands;
use lavashell_core::input_method::{FieldText, TextCommand, TextSession};
use lavashell_core::surface::SurfaceId;
use lavashell_platform::{Capability, SurfaceEvent};
use mirror::{FieldMirror, MirroredEdit, SeenText};
use std::sync::mpsc;

inventory::submit! { ServedCapability(Capability::InputMethods) }

pub(crate) enum FieldMessage {
    InputMethodAttached(Box<dyn InputMethodControl>),
    Edited(InputConnectionId, ImeEdit),
    EditedTextAsked(mpsc::SyncSender<Option<EditedText>>),
    EditorSettingsAsked(mpsc::SyncSender<Option<EditorSettings>>),
}

impl<P: NativeApi> HostScreen<P> {
    pub fn attach_input_method(&self, control: impl InputMethodControl + 'static) {
        let attached = FieldMessage::InputMethodAttached(Box::new(control));
        self.send(ScreenMessage::Field(attached));
    }

    pub fn edit_text(&self, connection: InputConnectionId, edit: ImeEdit) {
        self.send(ScreenMessage::Field(FieldMessage::Edited(connection, edit)));
    }

    pub fn edited_text(&self) -> Result<Option<EditedText>, RunEnded> {
        self.ask_field(FieldMessage::EditedTextAsked)
    }

    pub fn editor_settings(&self) -> Result<Option<EditorSettings>, RunEnded> {
        self.ask_field(FieldMessage::EditorSettingsAsked)
    }

    fn ask_field<T>(
        &self,
        question: impl FnOnce(mpsc::SyncSender<T>) -> FieldMessage,
    ) -> Result<T, RunEnded> {
        let (reply, answer) = mpsc::sync_channel(1);
        self.send(ScreenMessage::Field(question(reply)));
        answer.recv().map_err(|mpsc::RecvError| RunEnded)
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum AnchorReport {
    Always,
    WhenMoved,
}

struct FieldSession {
    surface: SurfaceId,
    session: TextSession,
    mirror: FieldMirror,
    echoes: Echoes,
}

impl FieldSession {
    fn new(surface: SurfaceId, session: TextSession) -> Self {
        Self {
            surface,
            mirror: FieldMirror::of(&session.text),
            session,
            echoes: Echoes::default(),
        }
    }

    fn see(&mut self, seen: &FieldText) -> SeenText {
        if let FieldText::Surrounding(surrounding) = seen
            && self.echoes.recognize(surrounding) == Recognized::Echo
        {
            return SeenText::Same;
        }
        self.echoes.forget();
        self.mirror.see(seen)
    }

    fn apply(&mut self, edit: ImeEdit) -> Vec<TextCommand> {
        let current = self.mirror.app_state();
        let MirroredEdit { commands, shown } = self.mirror.apply(edit);
        if !shown.is_empty() {
            self.echoes.expect(current.into_iter().chain(shown));
        }
        commands
    }

    fn report<P: NativeApi>(&self, commands: Vec<TextCommand>, reports: &AospReports<P>) {
        for command in commands {
            reports.report((self.surface, SurfaceEvent::Text(command)));
        }
    }

    fn settings(&self, connection: InputConnectionId) -> EditorSettings {
        EditorKind::of(&self.session).settings(connection, self.mirror.initial_text())
    }
}

#[derive(Default)]
pub(super) struct EditedField {
    control: Option<Box<dyn InputMethodControl>>,
    shown: Option<SurfaceId>,
    session: Option<FieldSession>,
    held: HeldCommands,
    connection: InputConnectionId,
    cursor_updates: CursorUpdates,
    reported: Option<Utf16Selection>,
    anchored: Option<CursorAnchor>,
}

impl EditedField {
    pub(super) fn handle<P: NativeApi>(
        &mut self,
        message: FieldMessage,
        shown: Option<ShownSurface>,
        reports: &AospReports<P>,
    ) {
        match message {
            FieldMessage::InputMethodAttached(control) => {
                self.control = Some(control);
                if self.active().is_some() {
                    self.restart_input();
                }
            }
            FieldMessage::Edited(connection, edit) => {
                if connection == self.connection {
                    self.edit(edit, shown, reports);
                } else {
                    log::debug!(
                        "the input method edited the text through a connection that a restart replaced"
                    );
                }
            }
            FieldMessage::EditedTextAsked(reply) => {
                answer(
                    &reply,
                    self.active().and_then(|active| active.mirror.edited_text()),
                );
            }
            FieldMessage::EditorSettingsAsked(reply) => {
                let connection = self.connection;
                answer(
                    &reply,
                    self.active().map(|active| active.settings(connection)),
                );
            }
        }
    }

    pub(super) fn change_session<P: NativeApi>(
        &mut self,
        surface: SurfaceId,
        next: Option<TextSession>,
        shown: Option<ShownSurface>,
        reports: &AospReports<P>,
    ) {
        let Some(next) = next else {
            self.end_session();
            return;
        };
        let continued = (self.session.as_ref())
            .is_some_and(|current| current.surface == surface && current.session.id == next.id);
        if continued {
            self.continue_session(next, shown, reports);
        } else {
            self.start_session(FieldSession::new(surface, next));
        }
    }

    fn start_session(&mut self, session: FieldSession) {
        self.session = Some(session);
        if self.active().is_some() {
            self.restart_input();
            self.control(|control| control.show_soft_input());
        }
    }

    fn end_session(&mut self) {
        let was_active = self.active().is_some();
        self.session = None;
        if was_active {
            self.close_input();
        }
    }

    fn continue_session<P: NativeApi>(
        &mut self,
        next: TextSession,
        shown: Option<ShownSurface>,
        reports: &AospReports<P>,
    ) {
        let Some(current) = &mut self.session else {
            return;
        };
        let pressed_again = next.presses.0 > current.session.presses.0;
        let kind_changed = EditorKind::of(&current.session) != EditorKind::of(&next);
        let seen = current.see(&next.text);
        let ended_composition = seen == SeenText::Changed && current.mirror.is_composing();
        if seen == SeenText::Changed {
            current.mirror = FieldMirror::of(&next.text);
        }
        current.session = next;
        if ended_composition {
            current.report(vec![TextCommand::SetPreedit(None)], reports);
        }
        if self.active().is_none() {
            return;
        }
        match seen {
            SeenText::Changed => self.restart_input(),
            SeenText::SelectionMoved | SeenText::Same if kind_changed => self.restart_input(),
            SeenText::SelectionMoved => self.report_selection(),
            SeenText::Same => {}
        }
        if pressed_again {
            self.control(|control| control.show_soft_input());
        }
        if self.cursor_updates.monitor {
            self.report_anchor(shown, AnchorReport::WhenMoved);
        }
    }

    fn edit<P: NativeApi>(
        &mut self,
        edit: ImeEdit,
        shown: Option<ShownSurface>,
        reports: &AospReports<P>,
    ) {
        if self.active().is_none() {
            log::debug!(
                "the input method edited the text while no shown surface has a text session"
            );
            return;
        }
        match edit {
            ImeEdit::BeginBatchEdit => self.held.begin(),
            ImeEdit::EndBatchEdit => {
                if let Some(released) = self.held.end() {
                    self.report(released, shown, reports);
                }
            }
            ImeEdit::RequestCursorUpdates(updates) => {
                self.cursor_updates = updates;
                if updates.immediate {
                    self.report_anchor(shown, AnchorReport::Always);
                }
            }
            edit => {
                let Some(active) = &mut self.session else {
                    return;
                };
                let commands = active.apply(edit);
                if let Some(released) = self.held.pass(commands) {
                    self.report(released, shown, reports);
                }
            }
        }
    }

    fn report<P: NativeApi>(
        &mut self,
        commands: Vec<TextCommand>,
        shown: Option<ShownSurface>,
        reports: &AospReports<P>,
    ) {
        if let Some(active) = self.active() {
            active.report(commands, reports);
        }
        self.report_selection();
        if self.cursor_updates.monitor {
            self.report_anchor(shown, AnchorReport::WhenMoved);
        }
    }

    fn report_selection(&mut self) {
        if self.held.is_holding() {
            return;
        }
        let current = self
            .active()
            .and_then(|active| active.mirror.reported_selection());
        if current == self.reported {
            return;
        }
        if let Some(selection) = &current {
            self.control(|control| {
                control.update_selection(selection.selection.clone(), selection.composing.clone());
            });
        }
        self.reported = current;
    }

    fn report_anchor(&mut self, shown: Option<ShownSurface>, report: AnchorReport) {
        let anchor = self.active().and_then(|active| {
            let caret = active.session.caret_rect?;
            let shown = shown.filter(|shown| shown.id == active.surface)?;
            Some(CursorAnchor {
                caret: shown.window_rect(caret),
                selection: active.mirror.anchored_selection(),
            })
        });
        let Some(anchor) = anchor else {
            return;
        };
        if report == AnchorReport::Always || self.anchored.as_ref() != Some(&anchor) {
            let reported = anchor.clone();
            self.control(move |control| control.update_cursor_anchor(reported));
            self.anchored = Some(anchor);
        }
    }

    fn restart_input(&mut self) {
        self.connection = self.connection.next();
        self.held.forget();
        self.cursor_updates = CursorUpdates::default();
        self.anchored = None;
        self.reported = self
            .active()
            .and_then(|active| active.mirror.reported_selection());
        self.control(|control| control.restart_input());
    }

    fn close_input(&mut self) {
        self.control(|control| control.hide_soft_input());
        self.restart_input();
    }

    fn active(&self) -> Option<&FieldSession> {
        (self.session.as_ref()).filter(|session| Some(session.surface) == self.shown)
    }

    fn control(&self, call: impl FnOnce(&dyn InputMethodControl)) {
        if let Some(control) = &self.control {
            call(&**control);
        }
    }
}

impl SurfaceFollower for EditedField {
    fn follow<P: NativeApi>(&mut self, change: ShownChange, reports: &AospReports<P>) {
        match change {
            ShownChange::Shown(surface) => {
                self.shown = Some(surface);
                if self.active().is_some() {
                    self.restart_input();
                }
            }
            ShownChange::Hidden => self.leave_shown_surface(reports),
            ShownChange::Dropped => {
                self.leave_shown_surface(reports);
                self.session = None;
            }
        }
    }
}

impl EditedField {
    fn leave_shown_surface<P: NativeApi>(&mut self, reports: &AospReports<P>) {
        let was_active = self.active().is_some();
        if was_active && let Some(active) = &mut self.session {
            let mut finished = self.held.release();
            finished.extend(active.apply(ImeEdit::FinishComposingText));
            active.report(finished, reports);
        }
        self.shown = None;
        if was_active {
            self.close_input();
        }
    }
}

fn answer<T>(reply: &mpsc::SyncSender<T>, value: T) {
    if reply.send(value).is_err() {
        log::debug!("the caller that asked about the edited field stopped waiting for the answer");
    }
}
